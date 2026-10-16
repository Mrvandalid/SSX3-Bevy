//! The board's snow spray (`DynamicSprayEmitter`, the rider's effects object
//! at machine `+0xB40`; `docs/code/effects.md`, *Snow spray*): ten dynamic
//! emitters, each ticked once a 60 Hz step with a place, a velocity and a
//! colour for its next slot (`dynemitter_tick_coloured` `0x371300`), and drawn
//! by the tinted dynamic-particle routine (VU1 routine 320) as
//! [`ssx3_script::particle::DynamicEmitter`] evaluates it.
//!
//! The step (`fx_spray_step` `0x2DF648`) measures the rider, asks for a
//! landing puff when its speed drops sharply, and runs the emitters' rules:
//! the carve spray (`fx_spray_carve` `0x2DFFE0`), the light dust
//! (`0x2DFBB0`), the plume behind the board (`0x2E0C10`), the breath
//! (`0x2E0E48`), the landing puffs (`0x2E12C0`), the side curtain
//! (`0x2E17A8`), the snow off the body (`0x2E1F88`) and the clumps off the
//! board (`0x2E1C98`). Places and velocities are in the game's axes (cm,
//! cm/s, Z up); colours as the record keeps them (1.0 the GS's 128).

use glam::{Vec3, Vec4};
use ssx3_script::particle::{DynamicEmitter, Particle, ParticleParams};

use ssx3_script::rand::Rand;

use crate::trail::FxRand;

/// The step (s): every rule ticks its emitter with 1/60 (the gp slots
/// `0x49EF18`…, all 0.016666668).
pub const DT: f32 = 0.016_666_668;

/// What a surface record (`C+0x438`, 0xB0 bytes) says about the spray:
/// words 20–32, as `0x2C2C40` builds the nineteen records (the effects
/// read no file for them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceSpray {
    /// 20, 21: the side curtain (emitter 7) and how high it starts (cm).
    pub curtain: bool,
    pub curtain_height: f32,
    /// 22: the plume behind the board (emitter 0).
    pub plume: bool,
    /// 23: how long snow builds up on the board while riding it (s), for
    /// the clumps (emitter 8).
    pub clumps: f32,
    /// 24, 25: landing puffs; big ones (emitter 5) and the lens splashes.
    pub puffs: bool,
    pub big_puffs: bool,
    /// 26: how a pending puff's strength decays a step.
    pub decay: f32,
    /// 27: the light dust's chance a step (emitter 3).
    pub dust: f32,
    /// 28, 29: the carve spray's chances, emitters 2 and 1.
    pub carve: [f32; 2],
    /// 30–32: the carve spray follows the wake, with a factor between
    /// these two.
    pub follow_wake: bool,
    pub wake_factor: [f32; 2],
}

#[allow(clippy::too_many_arguments)]
const fn s(curtain: bool, plume: bool, clumps: f32, puffs: bool, big_puffs: bool, decay: f32, dust: f32, carve: [f32; 2], follow_wake: bool, wake_factor: [f32; 2]) -> SurfaceSpray {
    SurfaceSpray { curtain, curtain_height: 45.0, plume, clumps, puffs, big_puffs, decay, dust, carve, follow_wake, wake_factor }
}

/// The nineteen surfaces' words 20–32 (`0x2C2C40`, after its loop of
/// defaults: every word written again per surface).
pub const SURFACES: [SurfaceSpray; 19] = [
    s(false, true, 2.0, true, false, 0.15, 0.0, [1.0, 0.1], true, [1.8, 2.4]),
    s(true, true, 3.0, true, false, 0.2, 0.0, [1.1, 0.32], true, [1.2, 1.3]),
    s(true, true, 4.0, true, true, 0.2, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(true, true, 5.0, true, true, 0.2, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [0.5, 0.0], false, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.2, [1.0, 1.0], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.6, [1.0, 0.4], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [0.5, 0.0], false, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(true, true, 5.0, true, true, 0.2, 0.0, [1.0, 0.4], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [0.4, 1.0], false, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [1.0, 1.0], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.2, [1.0, 1.0], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.0, [1.0, 1.0], true, [1.1, 1.1]),
    s(false, false, 0.0, false, false, 0.0, 0.2, [1.0, 1.0], true, [1.1, 1.1]),
];

/// A surface type's words; types past the table read surface 0's.
pub fn surface(kind: u16) -> &'static SurfaceSpray {
    SURFACES.get(usize::from(kind)).unwrap_or(&SURFACES[0])
}

/// The body bones the snow falls off in turn (`0x2DF1F8`, by name; some
/// twice).
pub const BODY_BONES: [&str; 30] = [
    "shinleft", "footleft", "shinright", "footright", "thighleft", "thighright", "hips", "lowerspine", "middlespine", "upperspine", "neck", "clavicleleft", "handright", "bicepleft", "biceptwistleft", "shinleft",
    "footleft", "shinright", "footright", "thighleft", "thighright", "hips", "lowerspine", "middlespine", "forearmleft", "handleft", "clavicleright", "bicepright", "biceptwistright", "forearmright",
];

/// A record (`DynamicSprayData`, 0xE8 bytes each, built in `fx_spray_init`
/// `0x2DE1D0`): the particle record and its four velocity factors (`+0xD8`
/// × the rider's velocity, `+0xDC` × the ground normal, `+0xE0` × the
/// normal × the speed, `+0xE4` × the side × the speed).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Record {
    pub params: ParticleParams,
    pub factors: [f32; 4],
}

/// A record's words: the count a slot, the time scale, the size (at birth,
/// at the end, its spread), the life, the first edge, the velocity and its
/// three spreads, the drift's Z, the colour at birth (R, G, B, A) and the
/// end's alpha (the end's RGB the same; no colour spreads), the texture
/// and its flipbook, the factors.
#[allow(clippy::too_many_arguments)]
fn record(count: u32, time_scale: f32, size: [f32; 3], life: f32, edge: Vec3, velocity: Vec3, spread: [Vec3; 3], drift: f32, colour: Vec4, end_alpha: f32, texture: u32, frames: f32, frame_rate: f32, factors: [f32; 4]) -> Record {
    Record {
        params: ParticleParams {
            count,
            trail: 0,
            duration: -1.0,
            time_scale,
            size: size[0],
            size_end: size[1],
            size_spread: size[2],
            life,
            life_spread: 0.0,
            trail_gap: 0.0,
            centre: Vec3::ZERO,
            edge_a: edge,
            edge_b: Vec3::ZERO,
            velocity,
            spread,
            drift: Vec3::new(0.0, 0.0, drift),
            colours: [colour, colour.with_w(end_alpha), Vec4::ZERO, Vec4::ZERO],
            texture,
            blend: 1,
            frames,
            frame_rate,
        },
        factors,
    }
}

/// The ten records. A player's rider (`C+0x870` ≥ 0, the object's
/// `+0x124`) gets the larger landing puffs (`0x2E23E0`).
pub fn records(player: bool) -> [Record; 10] {
    let even = |v: f32| [Vec3::new(v, 0.0, 0.0), Vec3::new(0.0, v, 0.0), Vec3::new(0.0, 0.0, v)];
    let white = |a: f32| Vec4::new(1.0, 1.0, 1.0, a);
    let (big, small) = if player { ([55.0, 170.0, 25.0], [30.0, 60.0, 20.0]) } else { ([24.75, 76.5, 5.0], [19.5, 39.0, 8.0]) };
    [
        // 0: the plume behind the board (`spry`).
        record(2, 2.5, [10.0, 35.0, 10.0], 0.6, Vec3::splat(5.0), Vec3::ZERO, even(50.0), -150.0, white(0.4), 0.0, 5, 1.0, 20.0, [0.4, 0.0, 0.0, 0.0]),
        // 1, 2: the carve spray (`tmb1`–`tmb8`).
        record(5, 1.0, [8.0, 0.0, 6.0], 1.0, Vec3::ZERO, Vec3::ZERO, even(200.0), -3000.0, white(1.0), 1.0, 14, 8.0, 30.0, [0.4, 1000.0, 0.02, 0.15]),
        record(6, 1.0, [2.5, 2.5, 1.2], 1.0, Vec3::ZERO, Vec3::ZERO, even(200.0), -3000.0, white(1.0), 1.0, 14, 8.0, 45.0, [0.4, 1000.0, 0.02, 0.3]),
        // 3: the light dust, grey.
        record(3, 1.0, [3.5, 0.0, 1.2], 1.0, Vec3::ZERO, Vec3::ZERO, even(100.0), -2500.0, Vec4::new(0.2, 0.2, 0.2, 1.0), 1.0, 14, 8.0, 45.0, [1.0, 900.0, 0.12, 0.25]),
        // 4: the breath (`brth`): its second spread is along X too.
        record(1, 1.1, [5.0, 32.0, 0.0], 0.45, Vec3::ZERO, Vec3::ZERO, [Vec3::new(40.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 40.0)], 300.0, white(0.08), 0.0, 25, 1.0, 20.0, [1.0, 0.0, 0.0, 0.0]),
        // 5, 6: the landing puffs (`impt`), big and small.
        record(2, 4.0, big, 1.0, Vec3::new(60.0, 60.0, 10.0), Vec3::new(0.0, 0.0, 400.0), [Vec3::new(500.0, 0.0, 0.0), Vec3::new(0.0, 500.0, 0.0), Vec3::new(0.0, 0.0, 200.0)], -1800.0, white(0.6), 0.0, 6, 1.0, 20.0, [0.0; 4]),
        record(1, 4.0, small, 1.0, Vec3::new(10.0, 10.0, 0.0), Vec3::new(0.0, 0.0, 200.0), [Vec3::new(60.0, 0.0, 0.0), Vec3::new(0.0, 60.0, 0.0), Vec3::ZERO], -1250.0, white(0.5), 0.0, 6, 1.0, 20.0, [0.0; 4]),
        // 7: the side curtain (`spry`).
        record(2, 1.5, [30.0, 65.0, 15.0], 0.6, Vec3::ZERO, Vec3::ZERO, even(40.0), -20.0, white(0.3), 0.0, 5, 1.0, 20.0, [0.65, 20.0, 0.0, 0.0]),
        // 8: clumps off the board.
        record(1, 1.75001, [40.0, 65.0, 10.0], 0.8, Vec3::ZERO, Vec3::ZERO, [Vec3::ZERO; 3], 0.0, white(0.35), 0.0, 5, 1.0, 20.0, [0.3, 0.0, 0.0, 0.0]),
        // 9: snow off the body.
        record(2, 1.5, [1e-5, 51.22, 0.0], 0.4, Vec3::ZERO, Vec3::ZERO, even(200.0), 0.0, white(0.25), 0.0, 5, 1.0, 20.0, [0.8, 0.0, 0.0, 0.0]),
    ]
}

/// The physics modes the step tells apart (`rider_physics_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Ground,
    Air,
    Tumble,
    Frozen,
    Rail,
    Arc,
}

/// A bone's matrix as the game keeps it: its X, Y and Z axes and its
/// place (rows 0–3).
pub type Bone = [Vec3; 4];

/// What the step reads of its rider each tick (game axes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    /// The velocity (the movement object's, and `C+0x1E0`).
    pub velocity: Vec3,
    /// The lean `C+0x1F0`, the brake `C+0x214`, the press's hold `C+0x274`.
    pub lean: f32,
    pub brake: f32,
    pub hold: f32,
    /// The stance flag `C+0x320`.
    pub stance: bool,
    /// A board press (`C+0x330`), with the anim on layer 2.
    pub press: Option<u16>,
    pub mode: Mode,
    /// The reset to the path (state 9).
    pub resetting: bool,
    /// The ground normal `C+0x370` and the board's side in the ground
    /// plane `C+0x3B0`.
    pub normal: Vec3,
    pub side: Vec3,
    pub surface: u16,
    /// `board_childg` (`C+0x8A4`), the head (`C+0x8A8`), the hips' place
    /// (`C+0x89C`) and the body bones' places ([`BODY_BONES`]).
    pub board: Bone,
    pub head: Bone,
    pub hips: Vec3,
    pub body: [Vec3; 30],
    /// The view record's ground colour (A, R, G, B; `+0x28`).
    pub ground: [f32; 4],
    /// The layer-2 anim's category is 0x1E (getting up).
    pub getting_up: bool,
    /// The view's weather value 5 (`fx_view_temperature`).
    pub temperature: f32,
    /// The rider's level of detail (`C+0x898`, `rider_lod`).
    pub lod: u8,
    /// The rider's wake (`ssx3_fx::wake`, stepped earlier in the tick): its
    /// newest segment's outer line's fan, while a segment lives
    /// ([`crate::wake::Wake::newest_outer_fan`]).
    pub wake: Option<Vec3>,
    /// An outfit's emitter rides the board (the attached emitters' flag,
    /// `Rider+0x88C`'s `+0xA0`, as their last step left it:
    /// [`crate::attached::Emitters::on_board`]).
    pub board_emitter: bool,
}

/// A puff asked for (`fx_spray_request_puff` `0x2E2108`): its strength
/// (`+0xE0`), place (`+0xF0`), normal (`+0x100`) and whether the step's own
/// landing test asked (`+0x114`). (The surface its callers pass is kept at
/// `+0x110` and read by nothing.)
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Puff {
    pub strength: f32,
    pub place: Vec3,
    pub normal: Vec3,
    pub landing: bool,
}

/// One of the ten emitters: on or off (`+0x174`, by the level of detail),
/// its ring, and the last velocity and colour it was given (a tick passes
/// none to keep them, `+0x1C0`, `+0x1D0`).
#[derive(Debug, Clone, PartialEq)]
pub struct Emitter {
    pub on: bool,
    pub ring: DynamicEmitter,
    velocity: Vec3,
    colour: Vec4,
}

impl Emitter {
    /// A ring set up from its record (`dynemitter_setup`): a flipbook
    /// starts on a random frame ([`setup_flip`]). `on` as given.
    pub(crate) fn new(params: ParticleParams, clock: &mut Rand, on: bool) -> Self {
        let mut ring = DynamicEmitter::coloured(params, 0);
        setup_flip(&mut ring, clock);
        Emitter { on, ring, velocity: Vec3::ZERO, colour: Vec4::ONE }
    }

    /// `dynemitter_tick_coloured` (`0x371300`) then `dynemitter_tick`
    /// (`0x370C10`): nothing while off; else the next slot, seeded from
    /// `rand_clock` when it emits.
    pub(crate) fn tick(&mut self, place: Vec3, velocity: Option<Vec3>, colour: Option<Vec4>, emit: bool, clock: &mut Rand) {
        if !self.on {
            return;
        }
        if let Some(v) = velocity {
            self.velocity = v;
        }
        if let Some(c) = colour {
            self.colour = c;
        }
        self.ring.stopped = !emit;
        self.ring.tick_drawing(place, self.velocity, self.colour, DT, &mut || clock.draw());
    }

    /// Slots with a particle in them (`+0x1E0`).
    pub fn live(&self) -> bool {
        self.ring.slots.iter().any(|s| s.2.is_some())
    }
}

/// The breath's state (`+0x14`–`+0x24`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Breath {
    /// Puffs owed (`+0x14`), exhaling (`+0x18`), exhaustion (`+0x1C`), the
    /// phase's clock and length (`+0x20`, `+0x24`).
    owed: f32,
    exhaling: bool,
    exhaustion: f32,
    clock: f32,
    length: f32,
}

/// A rider's spray (`DynamicSprayEmitter`).
#[derive(Debug, Clone, PartialEq)]
pub struct Spray {
    pub emitters: Vec<Emitter>,
    records: [Record; 10],
    /// A player's rider (`+0x124`), and the level of detail the emitters
    /// were switched for (`+0x128`).
    player: bool,
    lod: Option<u8>,
    /// The speed last step (`+0x74`).
    last_speed: f32,
    pub puff: Puff,
    /// The puffs' alpha (`+0x120`).
    puff_alpha: f32,
    /// Snow on the body (`+0x04`) and on the board (`+0x10`).
    body_snow: f32,
    board_snow: f32,
    breath: Breath,
    /// The body bone next to shed snow (`+0x78`).
    body_bone: usize,
    /// Driven by a cinematic (`C+0xAC4`): what its interface says, set by
    /// the caller before the tick's requests and step; `None` for a racer.
    pub driven: Option<Driven>,
}

/// An interface-driven rider (`C+0xAC4` set; `ssx3_race::nis::Interface`)
/// as the spray reads it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Driven {
    /// `+0xAD0` clear and `+0xAFC` set.
    pub marks: bool,
    /// On the ground (`+0xB00`, its probe's).
    pub ground: bool,
}

impl Driven {
    /// The board down and near puffs taken: both of the above.
    fn down(self) -> bool {
        self.marks && self.ground
    }
}

/// What a step leaves for others: the lens splashes a big puff asks for
/// (`splash_request(strength, place)`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Output {
    pub splash: Option<(f32, Vec3)>,
}

/// `dynemitter_setup` (`0x370908`)'s flipbook: with two frames or more it
/// starts on frame count × a `rand_clock` fraction (the draw's low 23 bits
/// as the mantissa of a float in [1, 2), less 1), else on 0.
pub(crate) fn setup_flip(ring: &mut DynamicEmitter, clock: &mut Rand) {
    let frames = ring.params.frames as i32;
    ring.flip = if frames < 2 { 0.0 } else { frames as f32 * (f32::from_bits(0x3F80_0000 | (clock.draw() & 0x7F_FFFF)) - 1.0) };
}

/// The effects' generator's next value less 1 (gp+0xA24).
pub(crate) fn r(rand: &mut FxRand) -> f32 {
    rand.0 = FxRand::step(rand.0);
    f32::from_bits(rand.0) - 1.0
}

impl Spray {
    /// `fx_spray_init` and its reset (`0x2DF0D8`): the records, the rings
    /// (`dynemitter_setup` on each in turn, `fx_spray_setup_rings`: a
    /// flipbook's first frame from `clock`, `rand_clock`), the puffs' alpha
    /// 0.5.
    pub fn new(player: bool, clock: &mut Rand) -> Self {
        let records = records(player);
        let emitters = records.iter().map(|rec| Emitter::new(rec.params, clock, false)).collect();
        Spray { emitters, records, player, lod: None, last_speed: 0.0, puff: Puff::default(), puff_alpha: 0.5, body_snow: 0.0, board_snow: 0.0, breath: Breath::default(), body_bone: 0, driven: None }
    }

    /// `fx_spray_reset` (`0x2DF0D8`, from `machine_reset`): the puffs'
    /// alpha 0.5 (`+0x120`), the snow on the body and board (`+0x04`,
    /// `+0x10`), the speed last step (`+0x74`), the exhaustion (`+0x1C`),
    /// the body bone (`+0x78`) and the puff pending (`+0xE0`) cleared
    /// (`+0x90`–`+0x9C`, the step's colour, it writes again before reading;
    /// `+0x80` and `+0x12C` likewise), and the emitters chosen at once for
    /// the level of detail `lod` (`fx_spray_lod`), the breath near for one
    /// its interface drives (`interface`: `C+0xAC4` as the reset runs, set
    /// by a cinematic's begin before it and cleared by `rider_restart`
    /// after its own). (The records again when `C+0x870`'s sign changed,
    /// which a rider's never does.)
    pub fn reset(&mut self, lod: u8, interface: bool) {
        self.puff_alpha = 0.5;
        self.board_snow = 0.0;
        self.last_speed = 0.0;
        self.body_snow = 0.0;
        self.breath.exhaustion = 0.0;
        self.body_bone = 0;
        self.puff.strength = 0.0;
        self.switch(lod, interface);
    }

    /// Which emitters run at a level of detail (`fx_spray_lod`, `0x2E2278`):
    /// near (0) all but the breath and the rest only for a player's rider
    /// (the breath too for one its interface drives, `C+0xAC4`, as it was
    /// when they were chosen); at 1 the plume
    /// and the puffs, the carve, dust, curtain and clumps a player's; far
    /// (2) the big puffs and a player's small ones.
    fn switch(&mut self, lod: u8, interface: bool) {
        let p = self.player;
        let on: [bool; 10] = match lod {
            0 => [true, p, p, p, p || interface, true, true, p, p, p],
            1 => [true, p, p, p, false, true, true, p, p, false],
            _ => [false, false, false, false, false, true, p, false, false, false],
        };
        for (e, on) in self.emitters.iter_mut().zip(on) {
            e.on = on;
        }
        self.lod = Some(lod);
    }

    /// A puff asked for at `place` (`fx_spray_request_puff`): taken when
    /// stronger than the one pending and 180 cm (a player's rider 100) or
    /// more from the last one's place; one the landing test didn't ask for
    /// counts double. (Nearer, an interface-driven rider's is taken too
    /// under three flags of its interface: `C+0xAD0` clear, `+0xAFC` and
    /// `+0xB00` set, [`Driven`].) The rider's code asks through `0x111AA0`
    /// (`ssx3_rider::board::PuffAsk`), never as a landing.
    pub fn request_puff(&mut self, strength: f32, place: Vec3, normal: Vec3, landing: bool) {
        let strength = strength.abs();
        let reach = if self.player { 100.0 } else { 180.0 };
        if self.puff.strength < strength {
            if (self.puff.place - place).length() <= reach && !self.driven.is_some_and(Driven::down) {
                return;
            }
            self.puff = Puff { strength: if landing { strength } else { strength + strength }, place, normal, landing };
        }
    }

    /// A step (`fx_spray_step`).
    pub fn step(&mut self, i: &Input, rand: &mut FxRand, clock: &mut Rand) -> Output {
        let mut out = Output::default();
        // The press's direction (`+0x12C`): toward the nose for the nose
        // presses and the pivots 0x25 and 0x26, by the stance.
        let press = match i.press {
            None => 0.0,
            Some(anim) => {
                let nose = (0x17..=0x1C).contains(&anim) || anim == 0x25 || anim == 0x26;
                if nose != i.stance { 1.0 } else { -1.0 }
            }
        };
        let e = {
            let e = -i.lean * (1.0 - i.brake.abs());
            if i.stance { -e } else { e }
        };
        let speed = i.velocity.length();
        let direction = if speed > 0.0 { i.velocity / speed } else { i.velocity };
        // Driven by its interface, the board is down only with `+0xAD0`
        // clear and `+0xAFC`, `+0xB00` set.
        let down = !matches!(i.mode, Mode::Air | Mode::Tumble | Mode::Rail) && !i.resetting && self.driven.is_none_or(Driven::down);
        let rec = surface(i.surface);
        let at = i.board[3];
        // A landing: the speed fell by more than 555.6 cm/s in a second's
        // worth of this step, above that speed; half the fall asks a puff.
        // Driven by its interface (`+0xAD0` clear, `+0xAFC` set), a fall of
        // 27.8 is one, and all of it asks.
        let fall = (self.last_speed - speed) * 59.999996;
        let (landing, fall) = match self.driven.filter(|d| d.marks) {
            Some(_) => (fall >= 27.777779, fall),
            None => (fall > 555.55554 && speed > 555.55554 && !i.resetting, fall * 0.5),
        };
        if down && landing {
            self.request_puff(fall, at + i.normal * 10.0, i.normal, true);
        }
        self.last_speed = speed;
        if self.lod != Some(i.lod) {
            self.switch(i.lod, self.driven.is_some());
        }
        let ground = i.ground;
        let colour = Vec4::new(ground[1] * 2.0, ground[2] * 2.0, ground[3] * 2.0, 1.0);
        let m = Measures { e, speed, direction, down, press, colour };
        if self.emitters[1].on {
            self.carve(i, &m, rec, rand, clock);
        }
        if self.emitters[3].on {
            self.dust(i, &m, rec, rand, clock);
        }
        if self.emitters[0].on {
            self.plume(i, &m, rec, rand, clock);
        }
        if self.emitters[4].on {
            self.breathe(i, &m, rand, clock);
        }
        if self.emitters[5].on {
            out.splash = self.landing_puffs(i, &m, rec, rand, clock);
        }
        if self.emitters[7].on {
            self.side_curtain(i, &m, rec, rand, clock);
        }
        if self.emitters[9].on {
            self.body_snow(i, &m, clock);
        }
        if self.emitters[8].on {
            self.clumps(i, &m, rec, rand, clock);
        }
        out
    }

    /// A place on the board (`0x2DE0C0`): along it ± 55 cm, toward the
    /// pressed end, and across it ± 10.
    fn jitter(i: &Input, press: f32, place: Vec3, rand: &mut FxRand) -> Vec3 {
        let h = (1.0 - press.abs()) * 55.0;
        let along = press * 55.0 - h + (h + h) * r(rand);
        let place = place + i.board[0] * along;
        place + i.board[2] * (r(rand) * 20.0 + -10.0)
    }

    /// The board's side in the ground plane, toward the edge it leans on.
    fn edge_side(i: &Input, e: f32) -> Vec3 {
        let s = i.board[0].cross(i.normal);
        if e < 0.0 { -s } else { s }
    }

    /// The record's four factors' velocity: × the velocity, × the normal,
    /// × the normal and the speed, × `side` and the speed.
    fn factor_velocity(&self, k: usize, i: &Input, speed: f32, side: Vec3) -> Vec3 {
        let f = self.records[k].factors;
        i.velocity * f[0] + i.normal * f[1] + i.normal * f[2] * speed + side * f[3] * speed
    }

    /// `fx_spray_carve` (emitters 2 and 1).
    fn carve(&mut self, i: &Input, m: &Measures, rec: &SurfaceSpray, rand: &mut FxRand, clock: &mut Rand) {
        const ORDER: [usize; 2] = [2, 1];
        // A burst at a pending puff no landing asked for.
        if self.puff.strength > 55.555557 && !self.puff.landing {
            for k in ORDER {
                let mut place = self.puff.place;
                if i.mode == Mode::Tumble {
                    let x = r(rand) * 110.0 + -55.0;
                    let y = r(rand) * 110.0 + -55.0;
                    place += Vec3::new(x, y, 0.0);
                }
                let mut a = (m.speed / 2.52).min(1.0);
                a *= a;
                if !rec.big_puffs {
                    a *= 0.4;
                }
                let b = (self.puff.strength / 833.3334).min(1.0);
                let x = r(rand) * 1000.0 + -500.0;
                let y = r(rand) * 1000.0 + -500.0;
                let z = r(rand) * 500.0;
                let v = (self.puff.normal * 1200.0 + Vec3::new(x, y, z)) * (a * b) + i.velocity * 0.75;
                self.emitters[k].tick(place, Some(v), Some(m.colour), true, clock);
            }
            return;
        }
        let on = rec.carve[0] > 0.01 || rec.carve[1] > 0.01;
        if !m.down || !on {
            for k in ORDER {
                self.emitters[k].tick(i.board[3], Some(Vec3::ZERO), None, false, clock);
            }
            return;
        }
        let a = clamp01((i.side.dot(m.direction).abs() * 1.5).min(1.0) + (m.e.abs() - -0.2) * 0.8);
        let b = (3.0 * (i.brake.abs() - 0.2)).max(i.hold.abs() - 0.4);
        let carving = b < a;
        let k = if carving { a * ((m.speed - 555.55554) / 1944.4445).clamp(0.0, 1.2) } else { b * ((m.speed - 416.6667) / 833.3334).clamp(0.0, 1.2) };
        let side = Self::edge_side(i, m.e);
        for (n, emitter) in ORDER.into_iter().enumerate() {
            let place = Self::jitter(i, m.press, i.board[3], rand);
            let emit = r(rand) < k * rec.carve[n];
            let v = if carving {
                match i.wake.filter(|_| rec.follow_wake) {
                    // On a surface whose spray follows the wake (word 30),
                    // while the wake has a segment, the spray is thrown
                    // along its newest one's outer line.
                    Some(w) => Self::follow_wake(i, w, side, rec, rand),
                    None => self.factor_velocity(emitter, i, m.speed, side * m.e.abs()),
                }
            } else {
                let f = (m.speed / 1250.0).min(1.0);
                let x = r(rand) * 400.0 + -200.0;
                let y = r(rand) * 400.0 + -200.0;
                let z = r(rand) * 200.0;
                i.velocity * 0.8 + i.normal * 1100.0 * f + Vec3::new(x, y, z) * f
            };
            self.emitters[emitter].tick(place, Some(v), Some(m.colour), emit, clock);
        }
    }

    /// The carve's velocity along the wake (`fx_spray_carve`, `0x2E0620`–
    /// `0x2E0810`): with w the wake's fan and three draws, a factor f
    /// between words 31 and 32, the fan × f, thrown out along the carve's
    /// side `side` by |w| × f × (0.8 r − 0.3), along the board by |w| ×
    /// (0.05 − 0.1 r) and up the normal by 0.84 |w|. The game's sums and
    /// products in its own grouping.
    fn follow_wake(i: &Input, w: Vec3, side: Vec3, rec: &SurfaceSpray, rand: &mut FxRand) -> Vec3 {
        let [lo, hi] = rec.wake_factor;
        let f = lo + (hi - lo) * r(rand);
        let out = r(rand) * 0.8 + -0.3;
        let len = w.length();
        let along = w * f + side * len * f * out;
        let back = (r(rand) * -0.1 + 0.05) * len;
        along + (i.board[0] * back + i.normal * (len * 0.84))
    }

    /// `fx_spray_dust` (emitter 3): grey dust off the board, by the carve
    /// and the brake and how fast (20–80 km/h).
    fn dust(&mut self, i: &Input, m: &Measures, rec: &SurfaceSpray, rand: &mut FxRand, clock: &mut Rand) {
        if m.down && r(rand) < rec.dust {
            let place = Self::jitter(i, m.press, i.board[3] + i.board[1] * 15.0, rand);
            let a = (i.side.dot(m.direction).abs() * 1.5).min(1.0);
            let a = clamp01((m.e.abs() - -0.2) * 0.8 + a);
            let k = (clamp01((i.brake.abs() - 0.2) * 3.0) * 0.3).max(a);
            let fast = clamp01((m.speed * 0.036 - 20.0) * DT);
            let emit = r(rand) < k * fast;
            let v = self.factor_velocity(3, i, m.speed, Self::edge_side(i, m.e));
            self.emitters[3].tick(place, Some(v), Some(m.colour), emit, clock);
        } else {
            self.emitters[3].tick(i.board[3], None, None, false, clock);
        }
    }

    /// `fx_spray_powder_plume` (emitter 0): every step on the ground above
    /// 222.2 cm/s on a surface with word 22, unless an outfit's emitter
    /// rides the board (`Rider+0x88C`'s `+0xA0`).
    fn plume(&mut self, i: &Input, m: &Measures, rec: &SurfaceSpray, rand: &mut FxRand, clock: &mut Rand) {
        if !m.down || m.speed <= 222.22223 || !rec.plume || i.board_emitter {
            self.emitters[0].tick(i.board[3], None, None, false, clock);
            return;
        }
        let place = Self::jitter(i, m.press, i.board[3] + i.board[1] * 15.0, rand);
        let f = self.records[0].factors;
        let v = i.velocity * f[0] + i.normal * f[1] + i.normal * f[2] * m.speed;
        self.emitters[0].tick(place, Some(v), Some(m.colour), true, clock);
    }

    /// `fx_spray_breath` (emitter 4): puffs from the mouth while exhaling,
    /// below 1111.1 cm/s, the colder and the more tired the stronger.
    fn breathe(&mut self, i: &Input, m: &Measures, rand: &mut FxRand, clock: &mut Rand) {
        let h = i.head;
        // The head's matrix × (−3, 0, 4, 1).
        let mouth = h[0] * -3.0 + h[1] * 0.0 + h[2] * 4.0 + h[3];
        let mut breath = self.breath;
        let emit = Self::breath_step(&mut breath, i, m, rand);
        self.breath = breath;
        match emit {
            Some(strength) => {
                let v = self.factor_velocity(4, i, m.speed, Vec3::ZERO) + h[1] * 150.0;
                self.emitters[4].tick(mouth, Some(v), Some(Vec4::new(1.0, 1.0, 1.0, strength)), true, clock);
            }
            None => self.emitters[4].tick(mouth, None, None, false, clock),
        }
    }

    /// The breath's clock: the strength of a puff due this step, if any.
    fn breath_step(b: &mut Breath, i: &Input, m: &Measures, rand: &mut FxRand) -> Option<f32> {
        if m.speed > 1111.1111 {
            b.owed = 0.0;
            return None;
        }
        // Getting up from a crash leaves the rider out of breath, which
        // passes over 10 s.
        let target = if i.getting_up { 1.0 } else { 0.0 };
        b.exhaustion = if b.exhaustion <= target { target } else { b.exhaustion - 0.001_666_666_8 };
        b.clock += DT;
        if b.length <= b.clock {
            b.clock = 0.0;
            b.exhaling = !b.exhaling;
            b.length = if b.exhaling { 0.4 } else { (1.0 - b.exhaustion) * 0.6 + 0.4 };
        }
        // No breath shows above 20 degrees.
        let strength = ((b.exhaustion + 0.5) * (1.0 - (i.temperature + 5.0) * 0.04)).clamp(0.0, 2.0);
        if !b.exhaling || strength <= 0.02 {
            b.owed = 0.0;
            return None;
        }
        // 18–24 puffs a second, thrown forward from the head.
        b.owed += (r(rand) * 6.0 + 18.0) * DT;
        if b.owed > 1.0 {
            b.owed -= 1.0;
            Some(strength)
        } else {
            None
        }
    }

    /// `fx_spray_landing_puffs` (emitters 6 and 5): a puff at the pending
    /// place while its strength lasts, decaying a step; the big one (on a
    /// surface with word 25, above 277.8) asks for lens splashes. The snow
    /// on the body builds with it.
    fn landing_puffs(&mut self, i: &Input, m: &Measures, rec: &SurfaceSpray, rand: &mut FxRand, clock: &mut Rand) -> Option<(f32, Vec3)> {
        let p = self.puff;
        if p.strength <= 27.777779 || !rec.puffs {
            self.emitters[6].tick(i.board[3], None, None, false, clock);
            self.emitters[5].tick(i.board[3], None, None, false, clock);
            self.puff.strength = 0.0;
            return None;
        }
        let (emit, idle) = if rec.big_puffs && p.strength > 277.77777 { (5, 6) } else { (6, 5) };
        // Not for a rider its interface drives.
        let splash = (emit == 5 && self.driven.is_none()).then_some((p.strength, p.place));
        let (lift, mut share) = if emit == 6 { (20.0, 0.5) } else { (45.0, 1.0) };
        let mut place = p.place + p.normal * lift;
        let k = clamp01(p.strength / 3333.3335);
        let t = self.body_snow;
        if !(t >= 1.0 && emit != 5) {
            if i.mode == Mode::Tumble {
                if t < 2.0 {
                    self.body_snow = (t + (k + k) * share).min(2.0);
                }
            } else {
                let room = if p.landing {
                    t < 1.0
                } else {
                    share *= 1.5;
                    t < 1.5
                };
                if room {
                    self.body_snow = (t + k * share).min(2.0);
                }
            }
        }
        let reach = if rec.big_puffs && self.player { 60.0 } else { 25.0 };
        let x = -reach + (reach + reach) * r(rand);
        let y = -reach + (reach + reach) * r(rand);
        place += Vec3::new(x, y, 0.0);
        // The velocity less 75% of its part into the ground.
        let v = i.velocity - i.normal * (i.velocity.dot(i.normal) * 0.75);
        let v = v * if p.landing { 0.3 } else { 0.4 };
        let target = if p.landing { 0.5 } else { 1.0 };
        self.puff_alpha = if self.puff_alpha < target { target } else { self.puff_alpha * 0.8 + target * 0.19999999 };
        self.emitters[emit].tick(place, Some(v), Some(m.colour.with_w(self.puff_alpha)), true, clock);
        self.emitters[idle].tick(p.place, None, None, false, clock);
        self.puff.strength = if p.strength >= 83.333336 { p.strength * if self.player { rec.decay } else { rec.decay * 0.4 } } else { 0.0 };
        splash
    }

    /// `fx_spray_side_curtain` (emitter 7): a sheet of snow thrown up from
    /// above the board while it slides sideways on a surface with word 20,
    /// not in a press. (Its side throw is multiplied by 0.)
    fn side_curtain(&mut self, i: &Input, m: &Measures, rec: &SurfaceSpray, rand: &mut FxRand, clock: &mut Rand) {
        let across = (i.side.dot(m.direction).abs() * 2.0).min(1.0);
        let g = ((m.speed - 416.6667) / 1250.0).min(1.0);
        let chance = r(rand);
        if !m.down || ((i.lean.abs() + across) - 0.1) * g * g < chance * 0.4 || !rec.curtain || m.press.abs() >= 0.2 {
            self.emitters[7].tick(i.board[3], None, None, false, clock);
            return;
        }
        let h = r(rand) + 0.5;
        // Up the normal, and back three steps' travel.
        let place = i.board[3] + (i.normal * (h * rec.curtain_height) - i.velocity * 3.0 * DT * h);
        let forward = if i.stance { -i.board[0] } else { i.board[0] };
        let slip = (i.velocity - forward * m.speed) * 0.3;
        let f = self.records[7].factors;
        let v = i.velocity * f[0] + i.normal * f[1] + i.normal * f[2] * m.speed + slip;
        self.emitters[7].tick(place, Some(v), Some(m.colour), true, clock);
    }

    /// `fx_spray_body_snow` (emitter 9): while snow is on the body and the
    /// rider moves, one body bone in turn sheds it.
    fn body_snow(&mut self, i: &Input, m: &Measures, clock: &mut Rand) {
        if self.body_snow > 0.0 && m.speed > 83.333336 {
            let colour = m.colour.with_w(clamp01(self.body_snow * 1.5));
            let v = i.velocity * self.records[9].factors[0];
            self.emitters[9].tick(i.body[self.body_bone], Some(v), Some(colour), true, clock);
            self.body_bone = (self.body_bone + 1) % BODY_BONES.len();
            if i.mode != Mode::Tumble {
                self.body_snow = (self.body_snow - DT).max(0.0);
            }
        } else {
            self.emitters[9].tick(i.hips, None, None, false, clock);
        }
    }

    /// `fx_spray_board_clumps` (emitter 8): snow builds on the board while
    /// it rides a surface with word 23, and falls off in clumps once it
    /// leaves it (not falling fast, nor below 277.8 cm/s).
    fn clumps(&mut self, i: &Input, m: &Measures, rec: &SurfaceSpray, rand: &mut FxRand, clock: &mut Rand) {
        let building = m.down && rec.clumps >= 0.01;
        self.board_snow = if building { (self.board_snow + 0.010000001).min(rec.clumps) } else { (self.board_snow - DT).max(0.0) };
        let keep = (m.down || i.velocity.z >= -3333.3335) && m.speed >= 277.77777;
        if !keep {
            self.board_snow = 0.0;
        }
        if !building && self.board_snow > 0.0 {
            let mut a = clamp01(self.board_snow * 1.25);
            if i.velocity.z < 0.0 {
                a *= clamp01((i.velocity.z + 3333.3335) / 3333.3335);
            }
            let f = self.records[8].factors;
            let v = i.velocity * f[0] + i.board[1] * f[1] + i.board[1] * f[2] * m.speed;
            let place = Self::jitter(i, m.press, i.board[3], rand);
            self.emitters[8].tick(place, Some(v), Some(m.colour.with_w(a)), true, clock);
        } else {
            self.emitters[8].tick(i.board[3], None, None, false, clock);
        }
    }

    /// Each running emitter's particles with its texture, as
    /// `fx_spray_draw` (`0x2E21F8`) draws them: only emitters on with live
    /// slots.
    pub fn particles(&self) -> impl Iterator<Item = (u32, Vec<Particle>)> + '_ {
        self.emitters.iter().filter(|e| e.on && e.live()).map(|e| (e.ring.texture(), e.ring.particles()))
    }

    /// [`Spray::particles`] with each particle's velocity and key
    /// ([`DynamicEmitter::particles_moving`]), and the ring's index: for the
    /// mods' drawings of the spray.
    pub fn particles_moving(&self) -> impl Iterator<Item = (usize, u32, Vec<(Particle, Vec3, u32)>)> + '_ {
        self.emitters.iter().enumerate().filter(|(_, e)| e.on && e.live()).map(|(k, e)| (k, e.ring.texture(), e.ring.particles_moving()))
    }
}

/// The step's measures (`+0x90`–`+0x12C`).
struct Measures {
    /// The carve (`+0xB4`): the lean less the brake, by the stance.
    e: f32,
    speed: f32,
    direction: Vec3,
    /// On the board (`+0xB0`).
    down: bool,
    press: f32,
    /// The ground colour × 2, alpha 1 (`+0x90`).
    colour: Vec4,
}

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rider riding along +X on flat snow at `speed`.
    fn rider(speed: f32) -> Input {
        Input {
            velocity: Vec3::new(speed, 0.0, 0.0),
            lean: 0.0,
            brake: 0.0,
            hold: 0.0,
            stance: false,
            press: None,
            mode: Mode::Ground,
            resetting: false,
            normal: Vec3::Z,
            side: Vec3::Y,
            surface: 0,
            // Away from the origin, where the last puff's place starts.
            board: [Vec3::X, Vec3::Z, Vec3::Y, Vec3::new(5000.0, 0.0, 0.0)],
            head: [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(0.0, 0.0, 150.0)],
            hips: Vec3::new(0.0, 0.0, 90.0),
            body: [Vec3::new(0.0, 0.0, 100.0); 30],
            ground: [0.5, 0.5, 0.5, 0.5],
            getting_up: false,
            temperature: 10.0,
            lod: 0,
            wake: None,
            board_emitter: false,
        }
    }

    fn seeded(s: &Spray, k: usize) -> usize {
        s.emitters[k].ring.slots.iter().filter(|s| s.2.is_some()).count()
    }

    #[test]
    fn the_rings_hold_a_life_of_steps() {
        let s = Spray::new(true, &mut Rand::seeded(1));
        let slots: Vec<usize> = s.emitters.iter().map(|e| e.ring.slots.len()).collect();
        assert_eq!(slots, [36, 60, 60, 60, 27, 60, 60, 36, 48, 24]);
        assert_eq!(records(true)[5].params.size_end, 170.0);
        assert_eq!(records(false)[6].params.size, 19.5);
    }

    #[test]
    fn a_carve_throws_spray_and_the_air_stops_it() {
        let mut s = Spray::new(true, &mut Rand::seeded(7));
        let mut rand = FxRand::default();
        let mut i = rider(2000.0);
        i.lean = 1.0;
        for _ in 0..60 {
            s.step(&i, &mut rand, &mut Rand::seeded(9));
        }
        let carved = seeded(&s, 2);
        assert!(carved > 20, "{carved}");
        assert_eq!(seeded(&s, 0), 36, "the plume emits every step");
        // An outfit's emitter on the board stops it.
        let mut flamed = Spray::new(true, &mut Rand::seeded(7));
        let mut fire = rider(2000.0);
        fire.board_emitter = true;
        for _ in 0..10 {
            flamed.step(&fire, &mut rand, &mut Rand::seeded(9));
        }
        assert_eq!(seeded(&flamed, 0), 0);
        i.mode = Mode::Air;
        for _ in 0..60 {
            s.step(&i, &mut rand, &mut Rand::seeded(9));
        }
        assert_eq!(seeded(&s, 2), 0);
    }

    #[test]
    fn a_landing_puffs_on_snow_but_not_on_ice() {
        for (surface, puffs) in [(0, true), (4, false)] {
            let mut s = Spray::new(true, &mut Rand::seeded(3));
            let mut rand = FxRand::default();
            let mut i = rider(2000.0);
            i.surface = surface;
            s.step(&i, &mut rand, &mut Rand::seeded(9));
            i.velocity.x = 1000.0;
            s.step(&i, &mut rand, &mut Rand::seeded(9));
            assert_eq!(seeded(&s, 6) > 0, puffs, "surface {surface}");
            if puffs {
                // Half the fall (60 000 cm/s²), decayed once by word 26.
                assert!((s.puff.strength - 30000.0 * 0.15).abs() < 1.0, "{}", s.puff.strength);
                assert!(s.puff.landing);
            }
        }
    }

    #[test]
    fn a_clean_landing_bursts_the_carve_spray() {
        let mut s = Spray::new(true, &mut Rand::seeded(5));
        let mut rand = FxRand::default();
        let i = rider(1500.0);
        s.request_puff(1500.0, Vec3::new(500.0, 0.0, 0.0), Vec3::Z, false);
        assert_eq!(s.puff.strength, 3000.0);
        s.step(&i, &mut rand, &mut Rand::seeded(9));
        assert_eq!((seeded(&s, 1), seeded(&s, 2)), (1, 1));
        // Too near the last puff, a stronger request is refused.
        s.puff.strength = 10.0;
        s.request_puff(5000.0, Vec3::new(550.0, 0.0, 0.0), Vec3::Z, false);
        assert_eq!(s.puff.strength, 10.0);
    }

    /// Draws the step takes from `rand`'s state: steps a copy until it meets
    /// the state the step left.
    fn draws(from: FxRand, to: FxRand) -> usize {
        let mut copy = from;
        (0..1000).find(|_| {
            let met = copy == to;
            copy.0 = FxRand::step(copy.0);
            met
        }).expect("within 1000 draws")
    }

    #[test]
    fn the_carve_follows_the_wake_with_three_draws_more() {
        let w = Vec3::new(-100.0, 300.0, 50.0);
        let mut i = rider(2000.0);
        i.lean = 1.0;
        let (start, mut plain, mut follow) = (FxRand::default(), FxRand::default(), FxRand::default());
        Spray::new(true, &mut Rand::seeded(4)).step(&i, &mut plain, &mut Rand::seeded(9));
        i.wake = Some(w);
        Spray::new(true, &mut Rand::seeded(4)).step(&i, &mut follow, &mut Rand::seeded(9));
        // On snow: the carve's two emitters (two for the place, one for the
        // gate, three for the wake each), the dust's chance, the plume's
        // place, the curtain's chance.
        assert_eq!((draws(start, plain), draws(start, follow)), (10, 16));
        // Ice (surface 4) doesn't follow the wake.
        i.surface = 4;
        let mut ice = FxRand::default();
        Spray::new(true, &mut Rand::seeded(4)).step(&i, &mut ice, &mut Rand::seeded(9));
        assert_eq!(draws(start, ice), 8);
    }

    #[test]
    fn the_wakes_velocity() {
        let i = rider(2000.0);
        let w = Vec3::new(-100.0, 300.0, 50.0);
        let side = Vec3::Y;
        let mut rand = FxRand::default();
        let v = Spray::follow_wake(&i, w, side, surface(0), &mut rand);
        let mut copy = FxRand::default();
        let (a, b, c) = (r(&mut copy), r(&mut copy), r(&mut copy));
        assert_eq!(copy, rand);
        let len = w.length();
        // A factor between words 31 and 32 (1.8–2.4 on snow).
        let f = 1.8 + 0.6 * a;
        let expect = w * f + side * len * f * (b * 0.8 - 0.3) + Vec3::X * ((c * -0.1 + 0.05) * len) + Vec3::Z * (len * 0.84);
        assert!((v - expect).length() < 0.01, "{v} {expect}");
    }

    #[test]
    fn the_breath_shows_in_the_cold_only() {
        for (temperature, shows) in [(10.0, true), (25.0, false)] {
            let mut s = Spray::new(true, &mut Rand::seeded(9));
            let mut rand = FxRand::default();
            let mut i = rider(0.0);
            i.temperature = temperature;
            let mut puffs = 0;
            for _ in 0..120 {
                s.step(&i, &mut rand, &mut Rand::seeded(9));
                let ring = &s.emitters[4].ring;
                puffs += usize::from(ring.slots[(ring.head + 1) % ring.slots.len()].2.is_some());
            }
            // Exhales of 0.4 s, 18–24 puffs a second.
            assert_eq!(puffs > 0, shows, "{temperature}: {puffs}");
            assert!(puffs <= 20, "{puffs}");
        }
    }

    #[test]
    fn a_far_rider_keeps_only_the_big_puffs() {
        let mut s = Spray::new(false, &mut Rand::seeded(2));
        let mut i = rider(2000.0);
        i.lod = 2;
        s.step(&i, &mut FxRand::default(), &mut Rand::seeded(9));
        let on: Vec<bool> = s.emitters.iter().map(|e| e.on).collect();
        assert_eq!(on, [false, false, false, false, false, true, false, false, false, false]);
        i.lod = 0;
        s.step(&i, &mut FxRand::default(), &mut Rand::seeded(9));
        let on: Vec<bool> = s.emitters.iter().map(|e| e.on).collect();
        assert_eq!(on, [true, false, false, false, false, true, true, false, false, false]);
    }
}
