//! The rider's attached emitters (`cAttachedDynamicEmitter`, the container
//! at `Rider+0x88C`) and its outfit's (`Rider+0x890`; `docs/code/effects.md`,
//! *Attached and outfit emitters*): particle emitters an outfit's items
//! carry on the rider's bones (a flaming head or hands, hand flares, a
//! flaming or smoking board, Zoe's Mega Booster, Psymon's Firecrackers).
//! Each is a dynamic emitter ([`DynamicEmitter`], drawn by VU1 routine 162)
//! ticked once a 60 Hz step at its bone with a velocity, in the riders' tick
//! phase 12 (`0x120E88`), after the effects of phase 11; one on the board
//! stops the spray's plume ([`Emitters::on_board`]). Places and velocities
//! in the game's axes (cm, cm/s, Z up).

use glam::{Vec3, Vec4};
use ssx3_script::particle::{DynamicEmitter, Particle, ParticleParams};

use crate::ribbon::noise_fractal;
use crate::spray::{Bone, DT, r, setup_flip};
use crate::trail::FxRand;
use ssx3_script::rand::Rand;

/// The bone slots an emitter rides (`0x2F1FF0`, by name into the
/// container's `+0x04`; the last four `board_childg`, searched in the
/// board's part).
pub const BONES: [&str; 26] = [
    "head", "neck", "upperspine", "middlespine", "lowerspine", "hips", "clavicleleft", "bicepleft", "biceptwistleft", "forearmleft", "handleft", "clavicleright", "bicepright", "biceptwistright", "forearmright", "handright", "thighleft", "shinleft", "footleft", "thighright", "shinright", "footright",
    "board_childg", "board_childg", "board_childg", "board_childg",
];

/// The board's slots: its nose (75 cm along its X), its tail (−75), and
/// anywhere along it (170 cm × r − 85 along X, 28 × r − 14 across).
pub const BOARD_NOSE: usize = 0x17;
pub const BOARD_TAIL: usize = 0x18;
pub const BOARD: usize = 0x19;

/// The container's slots (`+0x6C`–`+0x90`) and the outfit object's
/// (`+0x10`, three words each).
const SLOTS: usize = 10;
const OUTFIT_SLOTS: usize = 15;

/// km/h to cm/s (gp−0x3930).
const KMH: f32 = 27.777_779;
/// A chance or a noise gate this high always passes (gp−0x3934).
const ALWAYS: f32 = 0.99;

/// The twenty types (`AttachedEmitterTypeData`, 0x110 bytes, a table of
/// 0x1540 bytes at gp+0xAD8 that the static initialisers `0x2F80D8` (0–9)
/// and `0x2F9560` (10–19) fill, word by word, from constants), as (word,
/// value) with every other word 0. Words 0–53 are a particle record
/// ([`ParticleParams::from_words`]; the count, trail, texture, blend and
/// frame count kept as integers), then [`Type`]'s. Read from the
/// executable by running the two initialisers' stores.
const TYPES: [&[(u8, f32)]; 20] = [
    &[(0, 1.0), (2, -1.0), (3, 1.0), (4, 40.0), (5, 1.0), (21, 150.0), (25, 150.0), (29, 150.0), (33, 1.0), (34, 1.0), (35, 1.0), (36, 1.0), (37, 1.0), (38, 1.0), (39, 1.0), (40, 1.0), (49, 5.0), (50, 1.0), (51, 20.0), (52, 1.0), (53, 20.0), (54, 1.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 1.0), (2, -1.0), (3, 1.5), (4, 70.0), (5, 0.25), (6, 50.0), (12, 10.0), (16, 10.0), (21, 100.0), (25, 100.0), (29, 100.0), (32, 1690.0), (33, 1.0), (34, 1.0), (35, 1.0), (36, 1.0), (38, 1.0), (49, 24.0), (52, 1.0), (53, 20.0), (54, 1.0), (57, 3.0), (59, 3.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 1.0), (2, -1.0), (3, 1.0), (4, 30.0), (5, 0.16501), (21, 50.0), (25, 100.0), (29, 100.0), (32, 655.0), (33, 1.0), (34, 1.0), (35, 1.0), (36, 1.0), (38, 1.0), (49, 24.0), (52, 1.0), (53, 20.0), (54, 1.0), (57, 10.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 1.0), (2, -1.0), (3, 1.0), (4, 55.55201), (5, 0.1), (21, 50.0), (25, 500.0), (29, 500.0), (32, -200.0), (33, 1.0), (34, 1.0), (35, 0.2), (36, 0.2), (38, 1.0), (39, 0.2), (40, 0.2), (49, 24.0), (52, 1.0), (53, 20.0), (54, 1.0), (57, 10.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 2.0), (2, -1.0), (3, 1.0), (4, 100.0), (5, 0.4), (21, 100.0), (25, 100.0), (29, 100.0), (32, 500.0), (33, 1.0), (34, 1.0), (35, 1.0), (36, 1.0), (38, 1.0), (49, 24.0), (51, 40.0), (52, 1.0), (53, 20.0), (54, 1.25), (58, 8.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 1.0), (2, -1.0), (3, 1.5), (4, 10.0), (5, 0.5), (21, 40.0), (25, 40.0), (29, 40.0), (32, 500.0), (33, 0.999), (34, 0.3995), (35, 0.4), (36, 0.4), (38, 0.09875), (39, 0.115), (40, 0.1075), (49, 25.0), (50, 1.0), (51, 120.0), (52, 1.0), (53, 20.0), (54, 0.8), (58, 7.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 2.0), (2, -1.0), (3, 1.0), (4, 24.0), (5, 0.1), (6, 6.0), (7, 0.1), (8, 0.09), (33, 1.0), (34, 0.045), (35, 0.00875), (36, 1.0), (38, 1.0), (39, 0.96675), (40, 1.0), (41, 0.5), (49, 5.0), (52, 1.0), (53, 20.0), (54, 1.2), (57, -21.5), (58, -13.75), (59, -21.5), (60, -372.75), (62, -3.0), (64, 140.0), (65, 1.0), (66, 1.0)],
    &[(0, 2.0), (2, -1.0), (3, 1.0), (4, 24.0), (5, 0.1), (6, 6.0), (7, 0.1), (8, 0.09), (33, 1.0), (34, 0.045), (35, 0.00875), (36, 1.0), (38, 1.0), (39, 0.96675), (40, 1.0), (41, 0.5), (49, 5.0), (52, 1.0), (53, 20.0), (54, 1.2), (57, -21.5), (58, 16.25), (59, -21.5), (60, -372.75), (62, -3.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 54.5)],
    &[(0, 3.0), (2, -1.0), (3, 1.0), (4, 6.97601), (5, 0.1), (6, 6.208), (7, 0.1), (8, 0.01), (12, 6.0), (16, 6.0), (24, 87.5), (28, 270.0), (33, 0.92425), (34, 1.0), (35, 1.0), (36, 0.42425), (38, 0.93575), (42, 0.115), (49, 5.0), (51, 20.6), (52, 1.0), (53, 20.0), (54, 1.2), (57, -39.5), (59, -21.5), (60, -394.25), (64, 110.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 8.0), (2, -1.0), (3, 1.0), (4, 6.97601), (5, 0.2), (6, 6.208), (7, 0.2), (8, 0.01), (12, 6.0), (16, 6.0), (24, 87.5), (28, 270.0), (33, 0.92425), (34, 1.0), (35, 1.0), (36, 0.42425), (38, 0.93575), (42, 0.115), (49, 5.0), (51, 20.6), (52, 1.0), (53, 20.0), (54, 1.2), (57, -39.5), (59, -21.5), (60, -394.25), (63, 110.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 5.0), (2, -1.0), (3, 0.8), (4, 5.0), (5, 0.25), (7, 0.1), (21, 400.0), (25, 400.0), (29, 400.0), (32, -185.0), (33, 1.0), (34, 1.0), (35, 0.391), (36, 0.059), (38, 1.0), (39, 0.97275), (46, 0.3515), (49, 41.0), (52, 1.0), (53, 20.0), (54, 1.2), (57, 16.25), (58, 3.0), (59, 18.0), (64, 140.0), (65, 1.0), (66, 0.45), (67, 0.7)],
    &[(0, 10.0), (2, -1.0), (3, 1.0), (4, 4.0), (5, 1.2), (6, 5.0), (7, 2.0), (12, 17.75), (16, 17.75), (21, 75.0), (25, 75.0), (29, 120.0), (32, 10.0), (33, 0.56375), (34, 0.76525), (35, 0.75725), (36, 0.7755), (38, 1.0), (39, 1.0), (40, 1.0), (42, 0.02975), (43, 0.02975), (46, 0.4395), (47, 0.43625), (48, 0.4485), (49, 5.0), (50, 1.0), (51, 70.0), (52, 1.0), (53, 20.0), (54, 1.1), (57, 75.0), (59, -60.0), (60, 172.5), (62, -223.0), (64, 55.0), (65, 1.0), (66, 0.42), (67, 0.2)],
    &[(0, 8.0), (1, 4.0), (2, -1.0), (3, 1.0), (4, 0.00001), (5, 0.01), (6, 10.112), (8, 0.001), (33, 1.0), (34, 1.0), (35, 0.37575), (36, 0.21975), (38, 1.0), (39, 0.97275), (42, 0.045), (43, 0.045), (44, 0.0485), (46, 0.2725), (49, 41.0), (52, 1.0), (53, 20.0), (54, 1.2), (57, 16.25), (58, 3.0), (59, 18.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 15.0), (2, -1.0), (3, 1.0), (4, 2.0), (5, 1.2), (6, 2.5), (7, 2.0), (12, 17.75), (16, 17.75), (21, 87.5), (25, 152.5), (29, 100.0), (32, 10.0), (33, 0.5755), (34, 0.66125), (35, 0.6485), (36, 0.66825), (38, 0.2725), (39, 0.2725), (40, 0.28475), (42, 0.02975), (43, 0.02975), (46, 0.24525), (47, 0.24525), (48, 0.26675), (49, 5.0), (50, 1.0), (51, 200.0), (52, 1.0), (53, 20.0), (54, 1.2), (57, 75.0), (59, -60.0), (60, 172.5), (62, -223.0), (63, 55.0), (64, 105.0), (65, 1.0), (66, 0.5), (67, 0.3)],
    &[(0, 10.0), (2, -1.0), (3, 1.0), (4, 3.52001), (5, 1.2), (6, 2.24), (7, 2.3), (12, 17.75), (16, 17.75), (21, 87.5), (25, 152.5), (29, 270.0), (32, 10.0), (33, 0.33), (34, 0.36125), (35, 0.3485), (36, 0.391), (42, 0.1295), (43, 0.1295), (46, 0.44525), (47, 0.44525), (48, 0.4665), (49, 5.0), (50, 1.0), (51, 300.0), (52, 1.0), (53, 20.0), (54, 1.1), (57, 75.0), (59, -60.0), (60, 200.0), (62, -273.0), (63, 105.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 0.4)],
    &[(0, 1.0), (2, -1.0), (3, 1.0), (4, 4.0), (5, 1.0), (33, 1.0), (34, 1.0), (35, 1.0), (36, 1.0), (37, 1.0), (38, 1.0), (39, 1.0), (40, 1.0), (49, 5.0), (50, 1.0), (52, 1.0), (53, 20.0), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 3.0), (2, -1.0), (3, 1.0), (4, 9.21601), (5, 0.09001), (6, 12.416), (7, 0.07625), (12, 0.1), (16, 0.1), (21, 20.0), (25, 20.0), (29, 20.0), (33, 0.45425), (36, 1.0), (38, 1.0), (39, 0.62725), (40, 0.98175), (49, 5.0), (52, 1.0), (53, 20.0), (54, 1.2), (57, 9.0), (58, 6.25), (59, 9.0), (64, 140.0), (65, 1.0), (66, 0.45), (67, 0.24)],
    &[(0, 8.0), (2, -1.0), (3, 1.0), (4, 19.39201), (5, 0.1), (6, 36.416), (7, 0.09), (12, 3.0), (16, 3.0), (21, 100.0), (25, 100.0), (29, 100.0), (33, 0.4605), (38, 1.0), (39, 1.0), (40, 1.0), (42, 1.0), (47, 1.0), (49, 38.0), (51, 1.75), (52, 1.0), (53, 20.0), (54, 1.2), (57, 36.0), (58, -15.25), (59, -12.0), (64, 140.0), (65, 1.0), (66, 0.7425), (67, 4.25)],
    &[(0, 3.0), (2, -1.0), (3, 1.0), (4, 16.25601), (5, 0.27251), (6, 11.968), (7, 0.13625), (14, 10.0), (15, 10.0), (16, 10.0), (21, 177.5), (25, 242.5), (29, 242.5), (32, -240.0), (33, 1.0), (34, 0.90275), (35, 0.545), (38, 0.16975), (39, 0.00875), (44, 0.1665), (46, 0.2425), (49, 41.0), (51, 2.4), (52, 1.0), (53, 20.0), (54, 1.5), (57, 15.25), (58, -9.25), (64, 140.0), (65, 1.0), (66, 1.0), (67, 1.0)],
    &[(0, 3.0), (2, -1.0), (3, 1.0), (4, 9.21601), (5, 0.09001), (6, 12.416), (7, 0.07625), (12, 0.1), (16, 0.1), (21, 20.0), (25, 20.0), (29, 20.0), (33, 0.45425), (36, 1.0), (38, 1.0), (39, 0.62725), (40, 0.98175), (49, 5.0), (52, 1.0), (53, 20.0), (54, 1.2), (57, 9.0), (58, -6.25), (59, 9.0), (64, 140.0), (65, 1.0), (66, 0.47275), (67, 0.2)],
];

/// A type's words past the particle record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Type {
    pub params: ParticleParams,
    /// × the rider's velocity, × the ground normal, × the normal × the
    /// speed (`+0xD8`–`+0xE0`, as the spray's records').
    pub factors: [f32; 3],
    /// An offset and a velocity in the bone's axes (`+0xE4`, `+0xF0`).
    pub offset: Vec3,
    pub velocity: Vec3,
    /// The speed it emits between (km/h, `+0xFC`, `+0x100`).
    pub speed: [f32; 2],
    /// Its chance a step (`+0x104`) and its noise gate (`+0x108`), each
    /// passing always from 0.99; the noise's rate (`+0x10C`, a second).
    pub chance: f32,
    pub noise: f32,
    pub noise_rate: f32,
}

/// Type `k` (0–19).
pub fn kind(k: usize) -> Type {
    let mut w = [0.0f32; 68];
    for &(i, v) in TYPES[k] {
        w[usize::from(i)] = v;
    }
    let mut record = [0.0; 56];
    record.copy_from_slice(&w[..56]);
    let v = |i: usize| Vec3::new(w[i], w[i + 1], w[i + 2]);
    Type { params: ParticleParams::from_words(&record), factors: [w[54], w[55], w[56]], offset: v(57), velocity: v(60), speed: [w[63], w[64]], chance: w[65], noise: w[66], noise_rate: w[67] }
}

/// One emitter (`cAttachedDynamicEmitter`, 0x210 bytes; `0x2F1490`,
/// `fx_attached_emitter_add` `0x2F1E58`): its type (`+0x20C`), the bone
/// slot it rides (`+0x200`), its ring, the last velocity given (a tick
/// passes none to keep it) and its noise's phase (`+0x208`).
#[derive(Debug, Clone, PartialEq)]
pub struct Attached {
    pub kind: usize,
    pub bone: usize,
    pub ring: DynamicEmitter,
    velocity: Vec3,
    phase: f32,
}

impl Attached {
    /// The ring set up from its type's record (vtable `0x487B58` `+0x1C`,
    /// `dynemitter_setup`: a flipbook's first frame from `rand_clock`).
    fn new(kind: usize, bone: usize, clock: &mut Rand) -> Self {
        let mut ring = DynamicEmitter::new(self::kind(kind).params, 0, Vec3::ZERO, 0);
        setup_flip(&mut ring, clock);
        Attached { kind, bone, ring, velocity: Vec3::ZERO, phase: 0.0 }
    }

    /// `dynemitter_tick` (`0x370C10`): the next slot, seeded from
    /// `rand_clock` when it emits.
    fn tick(&mut self, place: Vec3, velocity: Option<Vec3>, emit: bool, clock: &mut Rand) {
        if let Some(v) = velocity {
            self.velocity = v;
        }
        self.ring.stopped = !emit;
        self.ring.tick_drawing(place, self.velocity, Vec4::ONE, DT, &mut || clock.draw());
    }
}

/// What the step reads of its rider (game axes): the velocity (the
/// movement object's, `+0x6C0` vtable `+0x14`), the ground normal
/// (`C+0x370`), each slot's bone ([`BONES`]: unit axes and place, the
/// first bone table `Model+0x30`) and the model's scale (`+0x140`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    pub velocity: Vec3,
    pub normal: Vec3,
    pub bones: [Bone; 26],
    pub scale: Vec3,
}

/// A rider's emitters: the container's ten slots, the board flag (`+0xA0`)
/// and the outfit object's fifteen (container slot or −1 for a free one,
/// type, bone).
#[derive(Debug, Clone, PartialEq)]
pub struct Emitters {
    pub slots: [Option<Attached>; SLOTS],
    /// An emitter rides the board anywhere along it (slot 0x19): set by
    /// each step that has one, cleared by the next step first, and by a
    /// teleport (`0x2F1728`). The spray's plume reads it a tick later.
    pub on_board: bool,
    outfit: [(i32, usize, usize); OUTFIT_SLOTS],
}

impl Default for Emitters {
    fn default() -> Self {
        Emitters::new()
    }
}

impl Emitters {
    /// None worn (`fx_attached_emitters_new`, `0x2EC708`).
    pub fn new() -> Self {
        Emitters { slots: Default::default(), on_board: false, outfit: [(-1, 0, 0); OUTFIT_SLOTS] }
    }

    /// `fx_outfit_emitters_sync` (`0x2EC9E0`, run in phase 12 when the
    /// outfit object is marked: at the rider's construction, and when its
    /// outfit changes): each worn item's emitter (`(type, [bone; 2])`, the
    /// item's bytes 0x11–0x13, −1 for none) found among the outfit's slots
    /// by type and bone or added (`0x2EC8E8`, `0x2EC950`); a type from 0x32
    /// adds two, t − 0x32 and t − 0x31. The outfit's slots no item kept
    /// are removed (`0x2F1F40`).
    pub fn wear(&mut self, items: &[(i8, [i8; 2])], clock: &mut Rand) {
        let mut kept = [false; OUTFIT_SLOTS];
        for &(t, bones) in items {
            if t == -1 {
                continue;
            }
            for b in bones {
                if b == -1 {
                    continue;
                }
                let (t, b) = (i32::from(t), b as usize);
                let mut kind = t;
                if t > 0x31 {
                    kept[self.find_or_add((t - 0x32) as usize, b, clock)] = true;
                    kind = t - 0x31;
                }
                kept[self.find_or_add(kind as usize, b, clock)] = true;
            }
        }
        for (slot, keep) in self.outfit.iter_mut().zip(kept) {
            if slot.0 != -1 && !keep {
                if let Some(s) = self.slots.get_mut(slot.0 as usize) {
                    *s = None;
                }
                slot.0 = -1;
            }
        }
    }

    /// The outfit's slot holding `kind` on `bone`, else the first free one
    /// given a new emitter (the container's first free slot, or −1 past its
    /// ten); slot 0 when all fifteen are taken.
    fn find_or_add(&mut self, kind: usize, bone: usize, clock: &mut Rand) -> usize {
        if let Some(k) = self.outfit.iter().position(|&(i, t, b)| i != -1 && t == kind && b == bone) {
            return k;
        }
        let Some(k) = self.outfit.iter().position(|s| s.0 == -1) else { return 0 };
        let index = match self.slots.iter().position(Option::is_none) {
            Some(i) if kind < TYPES.len() && bone < BONES.len() => {
                self.slots[i] = Some(Attached::new(kind, bone, clock));
                i as i32
            }
            _ => -1,
        };
        self.outfit[k] = (index, kind, bone);
        k
    }

    /// `fx_attached_emitters_step` (`0x2F1730`): each emitter, in slot
    /// order, emits within its speed window, unless its chance (one draw
    /// from the effects' generator when below 0.99) or its noise gate turns
    /// it off; at its bone's place moved by its offset (the board's slots
    /// along the board: two draws for anywhere along it, which also marks
    /// [`Emitters::on_board`]) × the model's scale in the bone's axes; with
    /// the rider's velocity, the normal and the speed by its factors, plus
    /// its own velocity in the bone's axes.
    pub fn step(&mut self, i: &Input, rand: &mut FxRand, clock: &mut Rand) {
        self.on_board = false;
        let speed = i.velocity.length();
        for e in self.slots.iter_mut().flatten() {
            let t = kind(e.kind);
            // The emitter's own flag `+0x204` (0 from its set-up) lets the
            // speed window decide.
            let mut emit = t.speed[0] * KMH <= speed && speed <= t.speed[1] * KMH;
            if t.chance < ALWAYS && t.chance < r(rand) {
                emit = false;
            }
            if t.noise < ALWAYS {
                e.phase += t.noise_rate * DT;
                if 4.0 <= e.phase {
                    e.phase -= 4.0;
                }
                if t.noise < (noise_fractal(e.phase, 3) + 1.0) * 0.5 {
                    emit = false;
                }
            }
            let bone = i.bones[e.bone];
            let mut off = t.offset;
            match e.bone {
                BOARD => {
                    self.on_board = true;
                    let a = r(rand);
                    let b = r(rand);
                    off.x = off.x + a * 170.0 + -85.0;
                    off.z = off.z + b * 28.0 + -14.0;
                }
                BOARD_NOSE => off.x += 75.0,
                BOARD_TAIL => off.x -= 75.0,
                _ => {}
            }
            let off = off * i.scale;
            let turn = |v: Vec3| bone[0] * v.x + bone[1] * v.y + bone[2] * v.z;
            let place = if off == Vec3::ZERO { bone[3] } else { bone[3] + turn(off) };
            if emit {
                let [f0, f1, f2] = t.factors;
                let mut v = (i.velocity * f0 + i.normal * f1) + i.normal * f2 * speed;
                if t.velocity != Vec3::ZERO {
                    v += turn(t.velocity);
                }
                e.tick(place, Some(v), true, clock);
            } else {
                e.tick(place, None, false, clock);
            }
        }
    }

    /// Each emitter's particles (`fx_attached_emitters_draw` `0x2F1DB0`,
    /// `dynemitter_draw` on layer 7 while the rider is drawn): its texture,
    /// whether it adds (the record's blend 0, `Cs·As + Cd`; 1 blends
    /// `(Cs − Cd)·As + Cd`), and the particles.
    pub fn particles(&self) -> impl Iterator<Item = (u32, bool, Vec<Particle>)> + '_ {
        self.slots.iter().flatten().map(|e| (e.ring.texture(), e.ring.params.blend == 0, e.ring.particles()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(speed: f32) -> Input {
        let bone = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(1000.0, 0.0, 10.0)];
        Input { velocity: Vec3::new(speed, 0.0, 0.0), normal: Vec3::Z, bones: [bone; 26], scale: Vec3::ONE }
    }

    fn seeded(e: &Attached) -> usize {
        e.ring.slots.iter().filter(|s| s.2.is_some()).count()
    }

    #[test]
    fn the_board_types_flame_and_smoke() {
        let flame = kind(4);
        assert_eq!((flame.params.count, flame.params.texture, flame.params.blend), (2, 24, 0));
        assert_eq!((flame.params.size, flame.params.size_end, flame.params.life), (100.0, 40.0, 0.4));
        assert_eq!((flame.factors[0], flame.offset, flame.speed), (1.25, Vec3::new(0.0, 8.0, 0.0), [0.0, 140.0]));
        let smoke = kind(5);
        assert_eq!((smoke.params.texture, smoke.params.blend, smoke.params.size_end), (25, 1, 120.0));
        assert_eq!(smoke.params.colours[0].w, 0.999);
        // Zoe's Mega Booster: its own velocity backward, a noise gate on
        // the other one.
        assert_eq!(kind(6).velocity, Vec3::new(-372.75, 0.0, -3.0));
        assert_eq!((kind(10).noise, kind(10).noise_rate), (0.45, 0.7));
    }

    #[test]
    fn an_outfit_wears_one_emitter_a_type_and_bone() {
        let mut e = Emitters::new();
        // The Flaming Board and Smoking Board: each names the board twice.
        e.wear(&[(4, [25, 25]), (5, [25, 25]), (-1, [-1, -1])], &mut Rand::seeded(5));
        let worn: Vec<(usize, usize)> = e.slots.iter().flatten().map(|a| (a.kind, a.bone)).collect();
        assert_eq!(worn, [(4, 25), (5, 25)]);
        // A pair type: t − 0x32 and t − 0x31.
        let mut p = Emitters::new();
        p.wear(&[(0x33, [10, -1])], &mut Rand::seeded(5));
        let worn: Vec<(usize, usize)> = p.slots.iter().flatten().map(|a| (a.kind, a.bone)).collect();
        assert_eq!(worn, [(1, 10), (2, 10)]);
        // Taking the smoke off removes its emitter, the flame's stays.
        e.wear(&[(4, [25, -1])], &mut Rand::seeded(5));
        let worn: Vec<(usize, usize)> = e.slots.iter().flatten().map(|a| (a.kind, a.bone)).collect();
        assert_eq!(worn, [(4, 25)]);
    }

    #[test]
    fn a_board_emitter_draws_twice_and_marks_the_board() {
        let mut e = Emitters::new();
        e.wear(&[(4, [25, -1])], &mut Rand::seeded(5));
        let mut rand = FxRand::default();
        e.step(&input(1000.0), &mut rand, &mut Rand::seeded(9));
        assert!(e.on_board);
        let mut copy = FxRand::default();
        let (a, b) = (r(&mut copy), r(&mut copy));
        assert_eq!(copy, rand);
        let slot = &e.slots[0].as_ref().unwrap().ring.slots;
        // The newest slot: anywhere along the board, raised 8 cm up its Y.
        let (place, vel, seed) = slot[0];
        assert!(seed.is_some());
        let want = Vec3::new(1000.0 + a * 170.0 - 85.0, 8.0, 10.0 + b * 28.0 - 14.0);
        assert!((place - want).length() < 1e-3, "{place} {want}");
        assert_eq!(vel, Vec3::new(1250.0, 0.0, 0.0));
        // Above 140 km/h it stops emitting.
        let mut e2 = Emitters::new();
        e2.wear(&[(4, [25, -1])], &mut Rand::seeded(5));
        e2.step(&input(140.0 * KMH + 1.0), &mut rand, &mut Rand::seeded(9));
        assert_eq!(seeded(e2.slots[0].as_ref().unwrap()), 0);
        // A hand's emitter leaves the board's flag clear.
        let mut h = Emitters::new();
        h.wear(&[(2, [10, 15])], &mut Rand::seeded(5));
        h.step(&input(100.0), &mut rand, &mut Rand::seeded(9));
        assert!(!h.on_board);
    }
}
