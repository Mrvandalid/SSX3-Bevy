//! The riders' sounds as the game drives them (`docs/code/sound.md`): the
//! board's three loops, the takeoff, the landing and the wall hit. What to
//! play (a world bank and a slot in it), at what volume (0–127) and pitch
//! (4096 the sample's own rate), from the board's state; where it sits in 3D
//! and the playing itself are the viewer's.

use crate::board::Board;
use crate::camera::Mode;

/// The world's banks (`BANKS.INF` `[WORLD]`, indices from `0x285FD0`):
/// `zBxsfx`, `zboard`, `land`, `zboardSPU`, `Mtn`, `Transport`.
pub mod bank {
    pub const MAIN: u8 = 0;
    pub const BOARD: u8 = 1;
    pub const LAND: u8 = 10;
    pub const SPUBOARD: u8 = 0x10;
    pub const MOUNTAIN: u8 = 2;
    pub const TRANSPORT: u8 = 4;
}

/// A curve of five points, the game's (`sound_curve`, `0x290880`): between
/// the first pair of neighbouring xs that brackets x (in order, xs[i] ≤ x <
/// xs[i+1]) the line through them; else ys[0] below xs[0], ys[4] from xs[4]
/// on, and 0 in between (a curve whose xs go back can leave such gaps).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve {
    pub xs: [f32; 5],
    pub ys: [f32; 5],
}

impl Curve {
    /// From the ten words as the executable holds them, xs then ys.
    const fn bits(w: [u32; 10]) -> Self {
        let f = f32::from_bits;
        Curve { xs: [f(w[0]), f(w[1]), f(w[2]), f(w[3]), f(w[4])], ys: [f(w[5]), f(w[6]), f(w[7]), f(w[8]), f(w[9])] }
    }

    pub fn at(&self, x: f32) -> f32 {
        let (xs, ys) = (&self.xs, &self.ys);
        for i in 0..4 {
            if xs[i] <= x && x < xs[i + 1] {
                return ys[i] + (x - xs[i]) * (ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i]);
            }
        }
        if x < xs[0] {
            ys[0]
        } else if xs[4] <= x {
            ys[4]
        } else {
            0.0
        }
    }
}

/// Voice A's volume and pitch by speed (`0x482468`, `0x482490`).
const SPEED_VOLUME: Curve = Curve::bits([0x3980B51C, 0x3B275A77, 0x3CDCD0C1, 0x3E199C2B, 0x3E4CC18B, 0, 0x42CA0000, 0x42740000, 0, 0]);
const SPEED_PITCH: Curve = Curve::bits([0x3D4CCCCD, 0x3DCCCCCD, 0x3E19999A, 0x3E4CCCCD, 0x3E800000, 0x3F80027F, 0x3F99999A, 0x3FC00000, 0x40000000, 0x40000000]);
/// Voice B's, by group (`0x4824E8` … `0x4825B0`).
const CARVE: [(Curve, Curve); 3] = [
    (
        Curve::bits([0x3C978D50, 0x3DC1BFEC, 0x3EAFB56F, 0x3F3334EF, 0x3F800000, 0, 0x41800000, 0x41E00000, 0x42AC0000, 0x42D00000]),
        Curve::bits([0x3D4CCCCD, 0, 0x3F000000, 0x3F4E3187, 0x3F733333, 0x3F800000, 0x3F000000, 0x3F000000, 0x3F000000, 0x3F000000]),
    ),
    (
        Curve::bits([0x3C978D50, 0x3DCCCCCD, 0x3F000000, 0x3F3334DC, 0x3F73753E, 0x40000000, 0x41700000, 0x42000000, 0x42C20000, 0x42FE0000]),
        Curve::bits([0x3E1F4C3C, 0x3F800000, 0x3F000000, 0x3F4CCCCD, 0x3F733333, 0x3F7FFDED, 0x3F6F95AE, 0x3F400000, 0x3F264EC9, 0x3F000000]),
    ),
    (
        Curve::bits([0x3C978D50, 0x3DCCCCCD, 0x3F000000, 0x3F19999A, 0x3F733333, 0x40000000, 0x41700000, 0x41F00000, 0x42480000, 0x42A00000]),
        Curve::bits([0x3D4CCCCD, 0x3E4CCCCD, 0x3F000000, 0x3F4CCCCD, 0x3F733333, 0x3F800000, 0x3F666666, 0x3F400000, 0x3F266666, 0x3F000000]),
    ),
];
/// Voice C's (`0x4825D8` … `0x482678`): groups 0 and 1 a volume and a pitch
/// curve, group 2 a pitch curve only.
const EDGE_VOLUME: [Curve; 2] = [
    Curve::bits([0x3C2488AB, 0x3E800017, 0x3EFFF397, 0x3F423F1B, 0x3F800000, 0, 0x41300000, 0x42100000, 0x428E0000, 0x42D60000]),
    Curve::bits([0x3C23D70A, 0x3E800114, 0x3F000062, 0x3F666666, 0x3F800000, 0, 0x42440000, 0x426C0000, 0x428C0000, 0x42FE0000]),
];
const EDGE_PITCH: [Curve; 3] = [
    Curve::bits([0, 0, 0x3EFFF98E, 0x3F4CCCCD, 0x3F800000, 0x3F800000, 0x3F000000, 0x3F000000, 0x3F000000, 0x3F000000]),
    Curve::bits([0x3D4CCCCD, 0x3E4CCCCD, 0x3F000000, 0x3F4CCCCD, 0x3F733333, 0x3F19E547, 0x3F000000, 0x3F1139C5, 0x3F000000, 0x3F000000]),
    Curve::bits([0x3D4CCCCD, 0x3E1E2663, 0x3F000000, 0x3F4CCCCD, 0x3F733333, 0x3F800000, 0x3F000000, 0x3F000000, 0x3F800B9D, 0x3F000000]),
];
/// The landing's volume by the speed into the ground (cm/s, `0x4826A0`).
const LAND_VOLUME: Curve = Curve::bits([0x42C80000, 0x43960000, 0x44480000, 0x44960000, 0x44FA0000, 0x41200000, 0x41E00000, 0x42080000, 0x42A00000, 0x42FE0000]);

/// The speed that counts as full (cm/s, `0x49BAC4`): 120 km/h.
const FULL_SPEED: f32 = 3333.3335;

/// A sound's class by the surface under the board (`0x291438`): 1 → 2;
/// 2, 3 and 13 → 1; 4 → 3; 7, 8 and 18 → 7; 9 → 5; 10 → 4; 11 → 8; the
/// rest 0. A class picks the slots, eight to a class.
pub fn surface_class(surface: u16) -> u8 {
    match surface {
        1 => 2,
        2 | 3 | 13 => 1,
        4 => 3,
        7 | 8 | 18 => 7,
        9 => 5,
        10 => 4,
        11 => 8,
        _ => 0,
    }
}

/// The surface the sounds read (`0x291438`): in physics mode 4 the rail's
/// (the sound object's `+0x598C`, [`Shared::rail_surface`]), else the
/// ground's (`Rider+0x438`).
fn sound_surface(b: &Board, mode: Mode, rail_surface: u16) -> u16 {
    if mode == Mode::Rail { rail_surface } else { b.surface }
}

/// What the board sounds keep in the one sound object (`[gp+0x428]`)
/// rather than per rider, never reset by a race or its restart (only the
/// functions that use them write them; their first values, the object's
/// construction, not read, taken as 0).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shared {
    /// The surface of the rail caught last, by any rider (`+0x598C`, which
    /// `rider_catch_rail` sets from `rail_find`'s hit just before physics
    /// mode 4, `0x106D0C`): what every rider on a rail reads.
    pub rail_surface: u16,
    /// Voice B's and C's last smoothed values by the rider's index
    /// (`+0x59B8` and `+0x5990`, ten each; the index is the rider
    /// interface's `+0x3C`, `0x140B80`: `Rider+0x86C`, its place in the
    /// race's list).
    pub carve: [f32; 10],
    pub edge: [f32; 10],
}

/// Which curves a class uses (`0x2931F8`): 0 for class 0; 1 for 1 and 2;
/// for 3, 2 on a rail and 0 elsewhere; 2 for 4 to 8; 0 past them (the
/// class 9 set in the air).
pub fn class_group(class: u8, mode: Mode) -> u8 {
    match class {
        1 | 2 => 1,
        3 if mode == Mode::Rail => 2,
        4..=8 => 2,
        _ => 0,
    }
}

/// The bank a class's slots are in (`0x2914E0`): the SPU bank up to class 3,
/// the main board bank above.
pub fn class_bank(class: u8) -> u8 {
    if class > 3 { bank::BOARD } else { bank::SPUBOARD }
}

/// What the board sounds read of a rider (`Rider+0x750` … `+0x75C`), set
/// by the ground steps alone and held otherwise: the speed's share of 120
/// km/h (`ground_post_step`, `0x13F178`), the lean's and the brake's sizes
/// (`+0x1F0`, `+0x214`), and how far the spring is pressed in, against its
/// second length (`ground_spring`, `0x13C878`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Feel {
    pub speed: f32,
    pub lean: f32,
    pub brake: f32,
    pub press: f32,
}

impl Feel {
    pub fn of(b: &Board) -> Self {
        Feel {
            speed: (b.speed() / FULL_SPEED).clamp(0.0, 1.0),
            lean: b.lean.value.abs(),
            brake: b.brake.value.abs(),
            press: if b.spring[1] > 0.0 { (-b.height / b.spring[1]).max(0.0) } else { 0.0 },
        }
    }
}

/// Which of a rider's board loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Voice A (`0x2914F8`, yours only): the SPU bank's slot 0, by speed.
    Speed,
    /// Voice B (`0x2919B0`): class × 8 + 4 for you, + 6 for an AI rider.
    Carve,
    /// Voice C (`0x292230`, yours only): class × 8 + 3, by the lean and brake.
    Edge,
}

/// One of the board's loops: what it plays and how loud and high this tick.
/// `restart` asks for its sound to be stopped and started anew (the class
/// changed, `0x2AB860` then the voice's starter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loop {
    pub kind: Kind,
    pub bank: u8,
    pub slot: u16,
    pub volume: i32,
    pub pitch: i32,
    pub restart: bool,
}

impl Loop {
    fn new(kind: Kind, class: u8, human: bool) -> Self {
        let (bank, slot) = match kind {
            Kind::Speed => (class_bank(0), 0),
            Kind::Carve => (class_bank(class), u16::from(class) * 8 + if human { 4 } else { 6 }),
            Kind::Edge => (class_bank(class), u16::from(class) * 8 + 3),
        };
        Loop { kind, bank, slot, volume: 0, pitch: 0x40, restart: true }
    }
}

/// A rider's board loops and what they keep between ticks
/// (`board_sound_start`, `0x292778`, and the loops' callbacks).
#[derive(Debug, Clone, PartialEq)]
pub struct BoardSounds {
    pub human: bool,
    pub feel: Feel,
    pub loops: Vec<Loop>,
    /// Each loop's class (B `Rider+0x768`, C `+0x76C`).
    class_b: u8,
    class_c: u8,
    /// The rider's index in the race's list (`Rider+0x86C`): its slot in
    /// [`Shared`]'s smoothing.
    index: usize,
}

impl BoardSounds {
    /// The loops started for a rider (`0x292778`): its mode and class taken,
    /// A and C for a human rider only, B for everyone. `index` is the
    /// rider's place in the race's list.
    pub fn start(b: &Board, human: bool, index: usize, shared: &Shared) -> Self {
        let mode = b.physics_mode();
        let class = surface_class(sound_surface(b, mode, shared.rail_surface));
        let mut loops = Vec::new();
        if human {
            loops.push(Loop::new(Kind::Speed, class, human));
        }
        loops.push(Loop::new(Kind::Carve, class, human));
        if human {
            loops.push(Loop::new(Kind::Edge, class, human));
        }
        BoardSounds { human, feel: Feel::default(), loops, class_b: class, class_c: class, index }
    }

    /// The ground steps' readings, after a step taken in physics mode 0.
    pub fn felt(&mut self, b: &Board) {
        self.feel = Feel::of(b);
    }

    /// The loops' callbacks, once a tick, before the 3D update
    /// (`0x2929E0`, `0x292AC8` or `0x292C20`, `0x292D40`). `silent`: the
    /// game paused (or the race's own hold, `0x26FFA8`).
    ///
    /// Each callback starts from volume 0 and pitch 0x40. A: in mode 0 by
    /// the speed, silent past the finish (`Rider+0x470` ≥ 0). Your B and C:
    /// in the air or a stall's arc (modes 1, 5) silent, a group-2 class
    /// turned to 9 so that the next ground restarts the loop; elsewhere a new
    /// class restarts it (silent this tick), the same class sets it by
    /// group. An AI rider's B: in modes 0 and 4 only, restarting on a new
    /// class and then setting the (stopped) old voice by group, so the new
    /// one stays silent a tick too. All are silent tumbling (mode 2).
    pub fn tick(&mut self, b: &Board, silent: bool, shared: &mut Shared) {
        let mode = b.physics_mode();
        let class = surface_class(sound_surface(b, mode, shared.rail_surface));
        let airborne = matches!(mode, Mode::Air | Mode::Arc);
        let f = self.feel;
        for k in 0..self.loops.len() {
            let mut l = self.loops[k];
            l.restart = false;
            let (mut volume, mut pitch) = (0, 0x40);
            match l.kind {
                Kind::Speed => {
                    if mode == Mode::Ground {
                        (volume, pitch) = (SPEED_VOLUME.at(f.speed) as i32, (SPEED_PITCH.at(f.speed) * 4096.0) as i32);
                    }
                    if b.finished {
                        volume = 0;
                    }
                }
                Kind::Carve | Kind::Edge if self.human => {
                    let held = if l.kind == Kind::Carve { &mut self.class_b } else { &mut self.class_c };
                    if airborne {
                        if class_group(*held, mode) == 2 {
                            *held = 9;
                        }
                    } else if class != *held {
                        *held = class;
                        l = Loop::new(l.kind, class, true);
                    } else if l.kind == Kind::Carve {
                        (volume, pitch) = self.carve(class, mode, shared);
                    } else {
                        (volume, pitch) = self.edge(class, mode, shared);
                    }
                }
                Kind::Carve | Kind::Edge => {
                    if matches!(mode, Mode::Ground | Mode::Rail) {
                        let restart = class != self.class_b;
                        if restart {
                            self.class_b = class;
                            l = Loop::new(Kind::Carve, class, false);
                        }
                        let set = self.carve(class, mode, shared);
                        if !restart {
                            (volume, pitch) = set;
                        }
                    }
                }
            }
            if mode == Mode::Tumble || silent {
                volume = 0;
            }
            l.volume = volume;
            l.pitch = pitch;
            self.loops[k] = l;
        }
    }

    /// Voice B's volume and pitch by group (`0x292FB8`/`0x293078` →
    /// `0x293260`, `0x293468`, `0x293670`): x = press × (1 − (lean +
    /// brake)), scaled down below a tenth of full speed; moved a quarter of
    /// the way from the last value (this rider index's) if more than 0.1
    /// from it.
    fn carve(&self, class: u8, mode: Mode, shared: &mut Shared) -> (i32, i32) {
        let f = self.feel;
        let mut x = f.press * (1.0 - (f.lean + f.brake));
        if f.speed < 0.1 {
            x *= f.speed * 10.0;
        }
        let prev = shared.carve[self.index];
        if (prev - x).abs() > 0.1 {
            x = prev + (x - prev) * 0.25;
        }
        shared.carve[self.index] = x;
        let (v, p) = &CARVE[usize::from(class_group(class, mode))];
        (v.at(x) as i32, (p.at(x) * 4096.0) as i32)
    }

    /// Voice C's by group (`0x293138` → `0x2938D8`, `0x293AE8`,
    /// `0x293CF0`): y = lean + brake (in group 1 scaled down below a tenth
    /// of full speed first), more than 0.1 from the last value it falls by
    /// half the gap and rises by an eighth; the pitch by the press.
    fn edge(&self, class: u8, mode: Mode, shared: &mut Shared) -> (i32, i32) {
        let f = self.feel;
        let group = usize::from(class_group(class, mode));
        let mut y = f.lean + f.brake;
        if group == 1 && f.speed < 0.1 {
            y *= f.speed * 10.0;
        }
        let prev = shared.edge[self.index];
        if (prev - y).abs() > 0.1 {
            y = if y < prev { prev - (prev - y) * 0.5 } else { prev + (y - prev) * 0.125 };
        }
        shared.edge[self.index] = y;
        let pitch = (EDGE_PITCH[group].at(f.press) * 4096.0) as i32;
        let mut volume = if group == 2 { 127 } else { EDGE_VOLUME[group].at(y) as i32 };
        if group != 1 && f.speed < 0.1 {
            volume = (volume as f32 * f.speed * 10.0) as i32;
        }
        (volume, pitch)
    }
}

/// A sound played once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OneShot {
    pub bank: u8,
    pub slot: u16,
    pub volume: i32,
    /// The 3D update's falloff and cutoff distances (m; the voice's `+0x88`
    /// and `+0x8C` from `0x2A96B0`). A falloff of 0 counts as 30 m; a
    /// cutoff of 0 is none.
    pub falloff: f32,
    pub cutoff: f32,
}

/// The takeoff (`0x293E98`; from the ground, an ollie, a press's ollie or
/// off a rail, as the physics mode turns 1): your rider's alone, the LAND
/// bank's class × 8 + 2 at the speed's share of 127 (64 at least), no 3D
/// distances set. The class is the ground's (the mode is already air). It
/// stops the last takeoff still playing.
pub fn takeoff(b: &Board, feel: &Feel) -> OneShot {
    let class = surface_class(b.surface);
    let volume = ((feel.speed * 127.0) as i32).clamp(64, 127);
    OneShot { bank: bank::LAND, slot: u16::from(class) * 8 + 2, volume, falloff: 0.0, cutoff: 0.0 }
}

/// The landing (`0x2945F8`, from a clean landing's scoring, `0x10E910`,
/// on the snow or catching a rail from the air, and as a crash's get-up
/// ends, `0x12D848`): the LAND bank's slot
/// class × 8 + 1 for you, class × 8 + 5 for an AI rider (heard only within
/// 100 m of the camera, `0x288868`), at a volume by the speed into the
/// ground (`Rider+0x770`, which only a touchdown sets: a rail catch reuses
/// the last); 30 m both ways. It stops the last landing still playing,
/// whoever's.
pub fn landing(b: &Board, impact: f32, human: bool, rail_surface: u16) -> OneShot {
    let class = surface_class(sound_surface(b, b.physics_mode(), rail_surface));
    let volume = (LAND_VOLUME.at(impact) as i32).clamp(0, 127);
    OneShot { bank: bank::LAND, slot: u16::from(class) * 8 + if human { 1 } else { 5 }, volume, falloff: 30.0, cutoff: 30.0 }
}

/// The wall hit (`0x2986D0`, from the ground's body collision): yours
/// alone, the MAIN bank's slot 54, at the default volume (127, the
/// library's defaults `0x3B9B70`),
/// 100 m both ways; not while the last one (category 6) still plays.
pub fn wall_hit() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 54, volume: 127, falloff: 100.0, cutoff: 100.0 }
}

/// The countdown's beep (`0x29C148`, MAIN 78, mix 5, no position): as the
/// countdown begins (`0x2349A8`, count 3) and at each whole second left
/// (`0x234B40`: the timer's ticks a multiple of 60, count = ticks / 60).
/// Counts 3 and 1 also cue the music.
pub fn countdown_beep() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 78, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// The go (`0x29C4D8`, as the gates open): MAIN 94 at 127, mix 9, no
/// position; it also starts the race's music and crowd.
pub fn go() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 94, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// The boost (`0x298AB8`, from `rider_boost` as a boost begins: the button
/// held, meter left, no boost yet), yours alone, no position, mix 9: the
/// boost begun with none running starts MAIN 122, a loop (the sound
/// object's `+0x59E4` counts the boosts, `+0x59E0` holds the voice) that
/// `sound_boost_end` (`0x299000`, from `rider_boost` as the boost ends and
/// `sound_reset_to_path`) stops when the count comes back to none; a boost
/// begun by the press itself (`BoostPressed`) adds MAIN 74.
pub fn boost_loop() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 122, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

pub fn boost_press() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 74, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// Boost pressed with the meter empty (`0x299090`, from `rider_boost`):
/// MAIN 108, yours alone, no position, mix 9.
pub fn boost_empty() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 108, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// The meter's gauge climbing into a new tenth (`meter_sounds_tick`
/// `0x29A868`, yours): MAIN 101 at 127, mix 9, no position,
/// [`METER_DELAY`] ms later (a timer), at the player's pitch, which then
/// rises by [`METER_PITCH_STEP`]; every meter gain or loss
/// (`rider_meter_add` → `meter_pitch_reset` `0x29A830`) sets it back to
/// 0x1000.
pub fn meter_tenth() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 101, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

pub const METER_DELAY: i32 = 150;
pub const METER_PITCH_STEP: i32 = 0x100;

/// The trick level's timer counting down (`meter_sounds_tick`, yours,
/// racing, before the finish, not held): its half-seconds (floor of 2 × the
/// timer) coming to 12, 10, 8, 6, 4, 3, 2 or 1, one below the last tick's:
/// MAIN 104 at 127, mix 9, no position.
pub fn level_tick() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 104, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// Whether the timer's half-seconds `now`, after `last`, tick.
pub fn level_ticks(now: u32, last: u32) -> bool {
    now > 0 && now + 1 == last && now < 13 && (now.is_multiple_of(2) || now < 5)
}

/// The trick level lost (`sound_level_lost` `0x2994E0`, from
/// `trick_hud_tick` as message 9 ends; yours, racing, before the finish,
/// not held): MAIN 105 at 127, mix 9, no position.
pub fn level_lost() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 105, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// The trick loop (`sound_trick_loop_start` `0x29AE08`, yours): MAIN 102
/// at 127, mix 9, no position, started as `trick_hud_tick` shows message
/// 10 (the letters the Ubers under way would light) and stopped as it
/// takes it off (`sound_trick_loop_stop` `0x29B0E8`), and at the race's
/// sound resets.
pub fn trick_loop() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 102, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// Message 10's transitions in `trick_hud_tick` (`0x117FE0`), followed by
/// `audio_rider_finish` (`0x286BC8`) when the rider crosses the line.
/// The message owns the start edge, even if no voice was obtained or the
/// finish has stopped it. A missing voice alone never starts another.
pub fn trick_loop_action(was_shown: bool, shown: bool, finishing: bool) -> TrickLoopAction {
    if finishing || (was_shown && !shown) {
        TrickLoopAction::Stop
    } else if !was_shown && shown {
        TrickLoopAction::Start
    } else {
        TrickLoopAction::Keep
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrickLoopAction {
    Start,
    Stop,
    Keep,
}

/// The points so far past another hundred (`sound_counter_wrap`
/// `0x29A500`, from `trick_hud_tick` while there are points; yours): their
/// value mod 100 below the last heard (`+0x5FA8`) plays MAIN 77 at 127,
/// mix 9, no position, the last such voice (`+0x5FAC`) stopped first.
pub fn counter_wrap() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 77, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// A scored jump that landed Ubers (`sound_trick_sequence_end`
/// `0x29B158`): MAIN 103 at 127, mix 9, no position, yours alone.
pub fn ubers_landed() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 103, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// A trick button refused on a rail (`sound_rail_uber` `0x299898`, from
/// `rail_uber_check` without the trick level's timer): MAIN 108 at 127,
/// mix 9, no position, yours alone.
pub fn rail_refused() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 108, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// A trick level reached (`sound_trick_level` `0x299360`, as
/// `trick_hud_tick` starts message 9 with the level's timer running; yours,
/// before the finish): MAIN 107 at 127, mix 9, no position, played
/// [`LEVEL_DELAY`] ms later (a timer, `0x2AD9C8`; the delay taken as
/// milliseconds); also the announcer by the level (`arcade_level_line`
/// `0x2A3928`: 16 at level 10, 4 below 5, else 8).
pub fn level_up() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 107, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

pub const LEVEL_DELAY: i32 = 400;

/// A crash's impact (`0x296038`: from `rider_crash` as the crash starts,
/// and at every hit of the air tumble): at a volume by the speed into the
/// ground (the curve `0x482710`, 127 throughout), on surfaces 2 and 3 the
/// LAND bank's slot 9, elsewhere MAIN 48 + (r & 0x7FFF) × 3 / 0x7FFF (48–50,
/// 51 at r's top value; r drawn from the sound object's generator,
/// `0x2ADC88`, `rand_clock`, only then); mix 5, at the rider, no distances
/// set. An AI rider's only within 100 m.
pub fn crash_impact(b: &Board, draw: impl FnOnce() -> u32) -> OneShot {
    let (bank, slot) = if matches!(b.surface, 2 | 3) { (bank::LAND, 9) } else { (bank::MAIN, 48 + ((draw() & 0x7FFF) * 3 / 0x7FFF) as u16) };
    OneShot { bank, slot, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// The tumble's loop along the ground (`0x296590`, `0x296BA8`): as phase 2
/// begins (the crash anim ending on the ground, `0x12CD20`, or the air
/// tumble touching down, `0x12D4E8`), MAIN 51 for a sliding tumble or one
/// without the board (categories 0x1D, 0x19), MAIN 52 for a rolling one, at
/// 127, mix 5, at the rider, kept at `Rider+0x774` / `+0x778` (not started
/// again while one plays). Every way out of phase 2 stops both
/// (`0x296B48`, `0x297160`, with 0.75 passed to the stop: a fade, taken
/// as seconds), as do a reset to the course and the scripts. An AI
/// rider's only within 100 m.
pub fn tumble_loop(sliding: bool) -> OneShot {
    OneShot { bank: bank::MAIN, slot: if sliding { 51 } else { 52 }, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// A recover tap (`0x29E2B8`, from `state_crash` when a press leaves the
/// meter below 1): yours, MAIN 95 at 127, mix 9, no position, its pitch
/// 4096 + ⌊min(meter, the last tap's meter) × 5⌋ × 80 (the last held per
/// player at the sound object's `+0x6080`, cleared as a crash starts,
/// `0x29E2A0`). Returns the sound and its pitch.
pub fn recover_tap(meter: f32, last: f32) -> (OneShot, i32) {
    let pitch = 0x1000 + ((meter.min(last) * 5.0) as i32 as i16 as i32) * 0x50;
    (OneShot { bank: bank::MAIN, slot: 95, volume: 127, falloff: 0.0, cutoff: 0.0 }, pitch)
}

/// Recovered (`0x29E698`, the press that fills the meter): yours, MAIN 96 at
/// 127, mix 9, no position, once a crash (the last tap's meter becomes 1).
pub fn recovered() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 96, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// Taking first place (`sound_place_change`, `0x299B50`, from
/// `rider_places`, for the local or focused rider while racing with two
/// riders or more): MAIN 109 at 127, mix 9, no position, queued as category
/// 1 for 200 frames unless a category-1 sound plays or the game is blocked.
/// A place gained or lost also asks for the pass lines (speech, not ported).
pub fn first_place() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 109, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// A rider effect's sound (`0x29CC00(sound, kind, rider, amount)`): yours
/// alone (when a rider is given), no position, mix 9, MAIN 112 for a speed
/// boost (kind 0, `rider_speed_boost` `0x10E770`), 113 a trick boost (1,
/// `0x10E7D0`), 117 a trick multiplier's meter gain (2, `0x10E830`; at
/// amounts 2, 3, 5 and 10 a crowd cue, `0x2A3BE0`), 118 the tricks' gain (3,
/// `0x10E8B8`), 116 otherwise (4, without a rider: `0x2308E8`, `0x244AC4`).
pub fn rider_effect(kind: u8) -> OneShot {
    let slot = match kind {
        0 => 112,
        1 => 113,
        2 => 117,
        3 => 118,
        _ => 116,
    };
    OneShot { bank: bank::MAIN, slot, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// A grab's tweak or Uber starting (`0x29A258`, from `grab_state` as it
/// plays the tweak's or the Uber's anim, `0x135640`): yours alone, MAIN
/// 119, mix 9, no position.
pub fn grab_tweak() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 119, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

/// The curve an impact's volume follows (`0x290938` table 0, `0x445498`),
/// by the rider's speed (cm/s).
const IMPACT_VOLUME: Curve = Curve::bits([0x43480000, 0x43C80000, 0x44098000, 0x44480000, 0x44480000, 0x42040000, 0x428C0000, 0x42C80000, 0x42FE0000, 0x42FE0000]);

/// A rider touching an instance's part (`0x295DB0`, from the rider's
/// contact): the volume of the part's impact sound by the rider's speed
/// (not truncated: the VU's square root goes straight in), 0–127. Which
/// sound, and the rest, is the world triggers' (`ssx3_audio::wtrig`).
pub fn impact_volume(speed: f32) -> i32 {
    (IMPACT_VOLUME.at(speed) as i32).clamp(0, 127)
}

/// The curve a bump's volume follows (`0x290938` table 1, `0x4454C0`),
/// by the size of the two riders' velocities added (cm/s).
const BUMP_VOLUME: Curve = Curve::bits([0x42C80000, 0x447A0000, 0x44FA0000, 0x457A0000, 0x457A0000, 0x41A00000, 0x428C0000, 0x42C80000, 0x42FE0000, 0x42FE0000]);

/// A bump that took (`0x2981B0`, from `rider_knock`'s bump events
/// `0x10E228` and `0x10E2E8`, wobble or crash): when either rider is the
/// human one, the knocked rider within 100 m (`0x288868`, `0x288930`), and
/// no category-7 sound playing: MAIN 54 at a volume by |v + v′| (truncated
/// to whole cm/s), mix 5, at the knocked rider, 100 m both ways; queued as
/// category 7.
pub fn bump(closing: f32) -> OneShot {
    let volume = (BUMP_VOLUME.at(closing.trunc()) as i32).clamp(0, 127);
    OneShot { bank: bank::MAIN, slot: 54, volume, falloff: 100.0, cutoff: 100.0 }
}

/// A punch that took (`0x297E60`, from the punch events `0x10E3A8` and
/// `0x10E468`): when either rider is the human one and no category-5 sound
/// plays, MAIN 90 at 127, mix 5, at the puncher, no distances; queued as
/// category 5. A punch that crashes its victim also has the puncher, if
/// human, hear MAIN 114 at 127, mix 9, no position, [`KNOCKOUT_DELAY`] ms
/// later (`0x298A28`, a timer of 250, taken as ms).
pub fn punch_hit() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 90, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

pub fn knockout() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 114, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

pub const KNOCKOUT_DELAY: i32 = 250;

/// The time warning (`time_warning_tick`, `0x29C9D0`, in the audio frame
/// after `trick_level_max_tick`): MAIN 78 at 127, mix 9, no position,
/// [`TIME_WARNING_DELAY`] ms later (a timer).
pub fn time_warning() -> OneShot {
    OneShot { bank: bank::MAIN, slot: 78, volume: 127, falloff: 0.0, cutoff: 0.0 }
}

pub const TIME_WARNING_DELAY: i32 = 450;

/// `time_warning_tick`'s whole seconds last seen (the sound object's
/// `+0x607C`; nothing but the tick writes it, so it carries over from one
/// event to the next; its first value, the object's construction, not
/// read, taken as 0).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TimeWarning {
    last: i32,
}

impl TimeWarning {
    /// One audio frame's look, outside a replay (`sound_game_blocked`).
    /// `limit`: the event's time limit in ticks while its timer runs (the
    /// `GameModeMan`'s `+0x78` with `+0x88` set; `None` otherwise);
    /// `no_checkpoints`: race rule bit 9 (`0x5302D0`), which drops the
    /// limit; `elapsed`: the race's elapsed ticks (the riders' manager's
    /// `+0x0C`, through `0x28AF00`). The seconds left are the limit's
    /// seconds (× 1/60, cut toward zero to an unsigned word, `0x4135E8`)
    /// less the elapsed ticks' (cut to a signed word), their signed
    /// remainder by 3600; a positive count unlike the last asks for the
    /// warning at 10, 8, 6 and 4 down to 1, and is kept. True: start the
    /// warning's timer.
    pub fn tick(&mut self, limit: Option<u32>, no_checkpoints: bool, elapsed: i32) -> bool {
        let Some(limit) = limit.filter(|_| !no_checkpoints) else { return false };
        const PER_TICK: f32 = 0.016_666_668;
        let limit_s = crate::fpu::mul(crate::fpu::from_u32(limit), PER_TICK) as u32;
        let elapsed_s = crate::fpu::mul(elapsed as f32, PER_TICK) as i32;
        let left = (limit_s as i32).wrapping_sub(elapsed_s) % 3600;
        if left <= 0 {
            return false;
        }
        let warn = left != self.last && matches!(left, 10 | 8 | 6 | 1..=4);
        self.last = left;
        warn
    }
}

/// The sound driver's 100-Hz timer passes (`0x2AD6C0`, `0x2AB610`),
/// paced from the port's 60-Hz fixed ticks, independently of audio frames.
#[derive(Debug, Default)]
pub struct SoundTimerClock {
    owed: u32,
}

impl SoundTimerClock {
    /// The driver continues while timer counters are held (`+0x94`).
    pub fn tick(&mut self, held: bool) -> u32 {
        self.owed += 100;
        let passes = self.owed / 60;
        self.owed %= 60;
        if held { 0 } else { passes }
    }
}

/// One running, one-shot timer pass (`timer_tick`, `0x2AB550`): subtract
/// 10 milliseconds, then fire when strictly below 5 milliseconds.
pub fn sound_timer_due(left: &mut i32) -> bool {
    *left -= 10;
    *left < 5
}

/// A world script's sound by its number (natives 30 and 31, `0x2971C8`,
/// `0x297678`): below 100 MOUNTAIN n, 100–149 bank 8, 150–199 bank 9 (n
/// less 100 or 150; banks the world list doesn't name), from 200 TRANSPORT
/// n − 200; at 127, mix 5, 300 m both ways, the reference volume 80 (so
/// × 127/80 before the clamp). Held (native 31), sound 201 reaches 400 m
/// with reference 50 for event ID 8 (Crow's Nest). `0x144BC0` returns the
/// selected event record; its first word is the ID, not the location or
/// event kind. Sound 102 is suppressed for ID 0 (Snow Jam), as is sound 0
/// everywhere. Unknown IDs leave the event-dependent requests unresolved.
/// Returns the sound and its reference volume when the request is settled.
pub fn world_sound(n: i32, held: bool, event_id: Option<i32>) -> Option<(OneShot, i32)> {
    if n == 0 || (n == 102 && event_id? == 0) {
        return None;
    }
    let (bank, slot) = match n {
        ..100 => (bank::MOUNTAIN, n),
        100..150 => (8, n - 100),
        150..200 => (9, n - 150),
        _ => (bank::TRANSPORT, n - 200),
    };
    let (distance, reference) = if held && n == 201 && event_id? == 8 { (400.0, 50) } else { (300.0, 80) };
    Some((OneShot { bank, slot: slot.max(0) as u16, volume: 127, falloff: distance, cutoff: distance }, reference))
}

/// The board loops' 3D distances (`0x2A96B0(100, −1)`).
pub const LOOP_DISTANCE: f32 = 100.0;

/// The grunt banks (`grunt_banks_load`, `0x29F120`): 14 holds the first
/// player's character's (`GRNT_<x>.BNK`, by its slot), 15 everyone else's
/// (`GRNT_AI.BNK`, two a character).
pub const GRUNT_PLAYER: u8 = 14;
pub const GRUNT_AI: u8 = 15;

/// The curve a grunt's volume follows (`0x290938` table 3, `0x445510`), by
/// the rider's speed (cm/s).
const GRUNT_VOLUME: Curve = Curve::bits([0x43FA0000, 0x447A0000, 0x44BB8000, 0x44FA0000, 0x451C4000, 0x42700000, 0x42960000, 0x42B40000, 0x42C80000, 0x42FE0000]);

/// A grunt's kind (`sound_grunt`'s third argument): 0 a crash or a knock,
/// 1 getting up from a rolling tumble, 2 a bump's.
pub mod grunt {
    pub const CRASH: u8 = 0;
    pub const GET_UP: u8 = 1;
    pub const BUMP: u8 = 2;
}

/// The grunt's slot in AI bank 15 (`grunt_character_slot`, `0x29F0A0`): the
/// character's for the normal outfit, 6 for variants 14, 16 and 21, else 7.
fn grunt_character_slot(character: usize, variant: u32) -> u16 {
    match variant {
        0 => character as u16,
        14 | 16 | 21 => 6,
        _ => 7,
    }
}

/// A grunt (`sound_grunt`, `0x29F388`, its gates in `ssx3_audio::speech`):
/// the first player's (`grunt_bank` `0x29F348`: player index 0) from bank
/// 14, slot random 0–2 getting up, 3–5 for a crash, and the next of 0–5 in
/// turn (`cycle`, the sound object's `+0x5734`) for a bump; anyone else's
/// from bank 15, the character's slot × 2 (+1 getting up). `draw` is the
/// sound object's generator (`0x2ADC88`), whose low 15 bits × 3 / 0x7FFF
/// pick among three. The volume by [`GRUNT_VOLUME`] of the speed, 0–127;
/// the falloff and cutoff 29.998 m (gp−0x457C) for a local human rider,
/// 100 m for others; mix 4 with the character's sub-scalar, at the rider;
/// queued as category 3 for 50 frames.
#[allow(clippy::too_many_arguments)]
pub fn grunt(kind: u8, first_player: bool, character: usize, variant: u32, speed: f32, local: bool, draw: impl FnOnce() -> u32, cycle: &mut u32) -> OneShot {
    let (bank, slot) = if first_player {
        let slot = match kind {
            grunt::GET_UP => (draw() & 0x7FFF) * 3 / 0x7FFF,
            grunt::CRASH => (draw() & 0x7FFF) * 3 / 0x7FFF + 3,
            _ => {
                let s = *cycle;
                *cycle = if s + 1 > 5 { 0 } else { s + 1 };
                s
            }
        };
        (GRUNT_PLAYER, slot as u16)
    } else {
        let s = grunt_character_slot(character, variant) * 2;
        (GRUNT_AI, if kind == grunt::GET_UP { s + 1 } else { s })
    };
    let volume = (GRUNT_VOLUME.at(speed) as i32).clamp(0, 127);
    let distance = if local { f32::from_bits(0x41EF_FB51) } else { 100.0 };
    OneShot { bank, slot, volume, falloff: distance, cutoff: distance }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_timer_clock_and_integer_boundaries() {
        let mut clock = SoundTimerClock::default();
        assert_eq!([clock.tick(false), clock.tick(false), clock.tick(false)], [1, 2, 2]);
        assert_eq!((0..60).map(|_| clock.tick(false)).sum::<u32>(), 100);
        for (delay, expected) in [(METER_DELAY, 15), (KNOCKOUT_DELAY, 25), (LEVEL_DELAY, 40)] {
            let mut left = delay;
            let fired = (1..=expected).find(|_| sound_timer_due(&mut left));
            assert_eq!(fired, Some(expected));
            assert_eq!(left, 0);
        }
        let mut left = 15;
        assert!(!sound_timer_due(&mut left)); // five left does not fire
        assert!(sound_timer_due(&mut left));
        let mut left = 14;
        assert!(sound_timer_due(&mut left)); // four left does
    }

    #[test]
    fn sound_timers_continue_driver_phase_while_held() {
        let mut clock = SoundTimerClock::default();
        let mut left = 20;
        for _ in 0..clock.tick(false) {
            assert!(!sound_timer_due(&mut left));
        }
        assert_eq!(left, 10);
        assert_eq!(clock.tick(true), 0);
        assert_eq!(left, 10);
        // The driver has continued through the hold, rather than saving
        // its two passes to be applied to the timer after resume.
        assert_eq!(clock.tick(false), 2);
        assert!(sound_timer_due(&mut left));
    }

    #[test]
    fn world_sounds_use_selected_event_id() {
        for held in [false, true] {
            assert!(world_sound(0, held, Some(8)).is_none());
            assert!(world_sound(102, held, Some(0)).is_none());
            let (s, reference) = world_sound(102, held, Some(8)).unwrap();
            assert_eq!((s.bank, s.slot, s.falloff, reference), (8, 2, 300.0, 80));
            assert!(world_sound(102, held, None).is_none());
        }
        let (special, reference) = world_sound(201, true, Some(8)).unwrap();
        assert_eq!((special.bank, special.slot, special.falloff, special.cutoff, reference), (bank::TRANSPORT, 1, 400.0, 400.0, 50));
        for (held, event) in [(false, 8), (true, 0), (true, 9)] {
            let (s, reference) = world_sound(201, held, Some(event)).unwrap();
            assert_eq!((s.falloff, s.cutoff, reference), (300.0, 300.0, 80));
        }
        // Missing setup cannot resolve either event-dependent request;
        // ordinary requests and one-shot 201 need no event identity.
        assert!(world_sound(201, true, None).is_none());
        assert!(world_sound(201, false, None).is_some());
        assert!(world_sound(217, true, None).is_some());
    }

    #[test]
    fn trick_loop_follows_message_edges_and_finish_stop() {
        use TrickLoopAction::{Keep, Start, Stop};
        assert_eq!(trick_loop_action(false, true, false), Start);
        // A held message does not retry an absent, expired or stopped voice.
        assert_eq!(trick_loop_action(true, true, false), Keep);
        assert_eq!(trick_loop_action(true, true, true), Stop);
        assert_eq!(trick_loop_action(false, true, true), Stop);
        assert_eq!(trick_loop_action(true, false, false), Stop);
        assert_eq!(trick_loop_action(false, false, false), Keep);
        // A later, newly shown message can start again: the original start
        // function has no permanent finished-rider guard.
        assert_eq!(trick_loop_action(false, true, false), Start);
    }

    /// An impact's volume: 33 up to 200 cm/s, 127 from 800.
    #[test]
    fn impact_volumes() {
        assert_eq!([0.0, 200.0, 300.0, 799.0, 800.0, 5000.0].map(impact_volume), [33, 33, 51, 126, 127, 127]);
    }

    /// The lookup as the game does it, out-of-order xs included.
    #[test]
    fn curves_as_the_game() {
        let c = Curve { xs: [0.0, 1.0, 2.0, 3.0, 4.0], ys: [10.0, 20.0, 30.0, 40.0, 50.0] };
        assert_eq!((c.at(-1.0), c.at(0.5), c.at(3.0), c.at(9.0)), (10.0, 15.0, 40.0, 50.0));
        // Voice B group 0's pitch: xs 0.05, 0, 0.5 …: below 0 → 1.0, from 0 to
        // 0.5 the second stretch (0.5 flat), 0.025 there too.
        let p = CARVE[0].1;
        assert_eq!((p.at(-0.1), p.at(0.025), p.at(0.3)), (1.0, 0.5, 0.5));
        // A gap: xs going back leaves 0 between them.
        let g = Curve { xs: [0.0, 1.0, 0.5, 2.0, 3.0], ys: [1.0, 2.0, 3.0, 4.0, 5.0] };
        assert_eq!(g.at(1.2), 0.0 + 3.0 + (1.2 - 0.5) * 1.0 / 1.5);
        assert_eq!(LAND_VOLUME.at(50.0), 10.0);
        assert_eq!(LAND_VOLUME.at(2500.0), 127.0);
        assert_eq!(SPEED_VOLUME.at(0.5), 0.0);
    }

    /// Coasting down a 10° slope of surface 2 that turns to 10 after 200 m:
    /// voice A sounds while slow and falls silent past a fifth of full speed;
    /// your voice B starts on class 1's slot 12 in the SPU bank and restarts
    /// on class 4's 36 in the main board bank (silent that tick).
    #[test]
    fn board_loops_follow_the_ride() {
        use crate::board::{Input, Tuning};
        use crate::collide::Builder;
        use crate::line::{Course, Line};
        use crate::race::Race;
        use crate::trick::TrickInput;
        use glam::Vec3;
        let (s, c) = 10f32.to_radians().sin_cos();
        let p = |x: f32, y: f32| Vec3::new(x * c, y, -x * s);
        let (h, edge) = (200_000.0, 20_000.0);
        let mut b = Builder::default();
        b.add_mesh(&[p(-h, -h), p(edge, -h), p(edge, h), p(-h, h)], None, [[0, 1, 2], [0, 2, 3]], 2, 0, 0);
        b.add_mesh(&[p(edge, -h), p(h, -h), p(h, h), p(edge, h)], None, [[0, 1, 2], [0, 2, 3]], 10, 0, 0);
        let w = b.build(4000.0);
        let line = Line::new((0..=200).map(|i| p(i as f32 * 500.0, 0.0)).collect());
        let finish = line.length() - 1000.0;
        let mut race = Race::new(&w, Course::from_line(line, finish), Tuning::default(), 1, true, 0.0);
        let mut shared = Shared::default();
        let mut sounds = BoardSounds::start(&race.racers[0].board, true, 0, &shared);
        assert_eq!(sounds.loops.iter().map(|l| (l.kind, l.bank, l.slot)).collect::<Vec<_>>(), [(Kind::Speed, bank::SPUBOARD, 0), (Kind::Carve, bank::SPUBOARD, 12), (Kind::Edge, bank::SPUBOARD, 11)]);
        let (mut slow_heard, mut fast_silent, mut restarted) = (false, false, None);
        for _ in 0..60 * 40 {
            let before = race.racers[0].board.physics_mode();
            race.step(&w, &Input::default(), &TrickInput::default());
            let board = &race.racers[0].board;
            if before == Mode::Ground {
                sounds.felt(board);
            }
            sounds.tick(board, false, &mut shared);
            let a = sounds.loops[0];
            slow_heard |= sounds.feel.speed < 0.02 && a.volume > 0;
            fast_silent |= sounds.feel.speed > 0.2 && a.volume == 0;
            let carve = sounds.loops[1];
            if carve.restart {
                restarted = Some((carve.bank, carve.slot, carve.volume));
            }
        }
        assert!(slow_heard && fast_silent, "{slow_heard} {fast_silent}");
        assert_eq!(restarted, Some((bank::BOARD, 36, 0)));
    }

    /// The recover taps step up by 80 per fifth of the meter, a tap behind;
    /// the impacts pick among MAIN 48–50 off the snow's surfaces 2 and 3.
    #[test]
    fn the_level_timer_ticks_through_its_last_six_seconds() {
        // Counting down a tick at a time from 20 s: half-seconds 12, 10,
        // 8, 6, 4, 3, 2, 1, each once.
        let (mut last, mut heard) = (0, Vec::new());
        let mut t = 20.0f32;
        while t > 0.0 {
            t = (t - 1.0 / 60.0).max(0.0);
            let now = (t * 2.0).floor() as u32;
            if level_ticks(now, last) {
                heard.push(now);
            }
            last = now;
        }
        assert_eq!(heard, [12, 10, 8, 6, 4, 3, 2, 1]);
    }

    #[test]
    fn the_time_warning_sounds_at_its_seconds() {
        // A 15 s limit counted a tick at a time: 10, 8, 6, 4, 3, 2 and 1
        // left, each once; nothing without a running limit or with rule 9.
        let mut w = TimeWarning::default();
        let heard: Vec<i32> = (0..=960).filter(|&e| w.tick(Some(900), false, e)).map(|e| 15 - e / 60).collect();
        assert_eq!(heard, [10, 8, 6, 4, 3, 2, 1]);
        let mut w = TimeWarning::default();
        assert!((0..=960).all(|e| !w.tick(None, false, e) && !w.tick(Some(900), true, e)));
    }

    #[test]
    fn crash_sounds() {
        assert_eq!(recover_tap(0.3, 0.0).1, 0x1000);
        assert_eq!(recover_tap(0.5, 0.45).1, 0x1000 + 2 * 80);
        let mut w = crate::collide::Builder::default();
        w.add_mesh(&[glam::Vec3::new(-1e4, -1e4, 0.0), glam::Vec3::new(1e4, -1e4, 0.0), glam::Vec3::new(1e4, 1e4, 0.0), glam::Vec3::new(-1e4, 1e4, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 7, 0, 0);
        let mut b = Board::spawn(&w.build(4000.0), glam::Vec3::ZERO, glam::Vec3::X);
        assert_eq!([0, 0x4000, 0x7FFE, 0x7FFF].map(|r| crash_impact(&b, || r).slot), [48, 49, 50, 51]);
        b.surface = 2;
        let i = crash_impact(&b, || unreachable!("no draw on surfaces 2 and 3"));
        assert_eq!((i.bank, i.slot), (bank::LAND, 9));
    }

    #[test]
    fn classes_groups_and_banks() {
        assert_eq!([0u16, 1, 2, 3, 4, 7, 9, 10, 11, 13, 18, 19].map(surface_class), [0, 2, 1, 1, 3, 7, 5, 4, 8, 1, 7, 0]);
        assert_eq!((class_group(3, Mode::Rail), class_group(3, Mode::Ground), class_group(9, Mode::Ground)), (2, 0, 0));
        assert_eq!((class_bank(3), class_bank(4)), (bank::SPUBOARD, bank::BOARD));
    }
}
