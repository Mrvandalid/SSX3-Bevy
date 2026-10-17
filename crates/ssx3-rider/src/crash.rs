//! Wipeouts (`docs/code/crash.md`): which crash a landing or a wall hit
//! starts, the crash state (8, `state_crash`, `0x12CB68`) and the tumble it
//! rides (physics mode 2, `0x136E98`), as the game runs them. The crash anim
//! plays while the rider slides; the rider then tumbles until slow enough, or
//! until the player has tapped the recover button enough; then gets up, back
//! to riding (or, in the air, to the air state), or lies still and goes back
//! to the course. Anim ids are the game's; [`clip`] gives each its clip in
//! `basic.afl`.

use crate::rand::Rand;
use std::f32::consts::TAU;

use glam::{Quat, Vec3};

/// The crash state's phase (its `+0x00`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Phase {
    /// 0: the crash anim plays out (`0x12CD20`).
    Crash,
    /// 1: tumbling through the air (`0x12D4E8`).
    Air,
    /// 2: tumbling along the ground (`0x12D160`).
    Ground,
    /// 3: getting up (`0x12D848`).
    GetUp,
    /// 4: lying still, then back to the course (`0x12D9D8`).
    Respawn,
}

/// How a step of the crash state ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    /// Still down.
    Down,
    /// Got up on the ground: riding (anim 5, state 0, physics mode 0).
    Ride,
    /// Got up in the air: the air state (anim 0x11F, state 5, physics mode 1).
    Air,
    /// Back to the course (`0x116120`: state 9, physics mode 3).
    Respawn,
}

/// One of the crash's anims: its clip in `basic.afl`, frames, looping (update
/// kind 2, else 1: once), category (the anim record's +0) and default blend.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CrashClip {
    pub clip: usize,
    pub frames: u16,
    pub looping: bool,
    pub category: u8,
    pub blend: f32,
}

impl CrashClip {
    /// Its length (s).
    /// As a sub-clip's (`0x313978`: (frames − 1) × 0.033333335 in the EE's
    /// arithmetic).
    pub fn length(&self) -> f32 {
        crate::fpu::mul(f32::from(self.frames - 1), crate::anim::FRAME_TIME)
    }
}

/// The crash anims 0x148–0x165 (category 27): frames, clips 395–424.
const CRASH_FRAMES: [u16; 30] = [11, 13, 14, 15, 20, 14, 16, 15, 16, 14, 13, 13, 14, 13, 20, 12, 12, 13, 14, 12, 15, 14, 6, 15, 15, 15, 15, 16, 9, 11];
/// Tumbling on the ground, 0x16A–0x174 (looping): clips 427–437.
const GROUND_FRAMES: [u16; 11] = [20, 20, 30, 30, 30, 30, 20, 20, 30, 30, 20];
/// Tumbling in the air, 0x175–0x17F (looping).
const AIR_CLIPS: [(usize, u16); 11] = [(453, 25), (454, 36), (455, 30), (456, 30), (457, 30), (458, 30), (459, 25), (461, 29), (460, 23), (462, 28), (463, 25)];
/// Coming down from the air tumble, 0x180–0x184: clips 448–452.
const TOUCHDOWN_FRAMES: [u16; 5] = [16, 22, 16, 20, 15];
/// Getting up from the ground, 0x185–0x18E: clips 438–447.
const GET_UP_FRAMES: [u16; 10] = [30, 26, 30, 31, 25, 31, 50, 37, 35, 40];
/// Getting up in the air, 0x18F–0x198.
const AIR_GET_UP_CLIPS: [(usize, u16); 10] = [(464, 31), (465, 31), (466, 30), (467, 31), (468, 25), (469, 29), (470, 31), (472, 30), (471, 24), (473, 25)];

/// The tumbles' categories by their place in the ground or air run: 0x1C
/// (rolling: they play out a loop before the speed is checked, and get up
/// below 1,666.7 cm/s), 0x1D (sliding), 0x19 (with the board gone).
fn tumble_category(i: u16) -> u8 {
    match i {
        0..=5 => 28,
        6..=9 => 29,
        _ => 25,
    }
}

/// The crash's anims by id (the anim records `0x446590` and the anim
/// database's clips).
pub fn clip(anim: u16) -> Option<CrashClip> {
    let once = |clip, frames, category, blend| CrashClip { clip, frames, looping: false, category, blend };
    let looping = |clip, frames, category| CrashClip { clip, frames, looping: true, category, blend: 0.23 };
    Some(match anim {
        0x148..=0x165 => once(395 + usize::from(anim - 0x148), CRASH_FRAMES[usize::from(anim - 0x148)], 27, 0.1),
        0x166 => once(345, 30, 27, 0.1),
        0x167 => once(346, 34, 27, 0.1),
        0x168 => once(425, 11, 23, 0.1),
        0x169 => once(426, 16, 22, 0.1),
        0x16A..=0x174 => looping(427 + usize::from(anim - 0x16A), GROUND_FRAMES[usize::from(anim - 0x16A)], tumble_category(anim - 0x16A)),
        0x175..=0x17F => {
            let (clip, frames) = AIR_CLIPS[usize::from(anim - 0x175)];
            looping(clip, frames, tumble_category(anim - 0x175))
        }
        0x180..=0x184 => once(448 + usize::from(anim - 0x180), TOUCHDOWN_FRAMES[usize::from(anim - 0x180)], if anim == 0x184 { 25 } else { 29 }, 0.1),
        0x185..=0x18E => once(438 + usize::from(anim - 0x185), GET_UP_FRAMES[usize::from(anim - 0x185)], 30, 0.0),
        0x18F..=0x198 => {
            let (clip, frames) = AIR_GET_UP_CLIPS[usize::from(anim - 0x18F)];
            once(clip, frames, 30, 0.0)
        }
        0x199 => once(474, 61, 26, 0.1),
        0x19A => once(475, 31, 31, 0.1),
        _ => return None,
    })
}

/// The ground tumble that follows each crash anim, 0x148–0x169
/// (`0x12DA88`); in the air its twin, 0xB on.
const TUMBLE: [u16; 34] = [
    0x16A, 0x16B, 0x16C, 0x170, 0x16E, 0x16F, 0x172, 0x173, 0x16D, 0x171, // 0x148–0x151, walls on the ground
    0x16A, 0x16B, 0x16C, 0x170, 0x16E, 0x173, 0x171, 0x16D, 0x16F, 0x172, // 0x152–0x15B, walls in the air
    0x170, 0x171, 0x16C, 0x16E, 0x173, 0x170, 0x170, 0x172, 0x16B, 0x16A, // 0x15C–0x165, landings
    0x170, 0x172, 0x174, 0x174, // 0x166–0x169
];

fn tumble(crash: u16, airborne: bool) -> u16 {
    let ground = TUMBLE.get(usize::from(crash.wrapping_sub(0x148))).copied().unwrap_or(0x170);
    if airborne { ground + 0xB } else { ground }
}

/// The air tumble for a ground one (`0x12DCB0`); the touchdowns go back to
/// their loops' twins.
fn to_air(anim: u16, board_lost: bool) -> u16 {
    if board_lost {
        return 0x17F;
    }
    match anim {
        0x16A..=0x173 => anim + 0xB,
        0x180..=0x183 => anim - 0x180 + 0x17B,
        _ => anim,
    }
}

/// The ground tumble for an air one, or a touchdown's loop (`0x12DD98`).
fn to_ground(anim: u16, board_lost: bool) -> u16 {
    if board_lost {
        return 0x174;
    }
    match anim {
        0x175..=0x17E => anim - 0xB,
        0x180..=0x183 => anim - 0x180 + 0x170,
        _ => anim,
    }
}

/// Coming down from a sliding air tumble (`0x12E468`).
fn touchdown(anim: u16) -> u16 {
    match anim {
        0x17B..=0x17F => anim - 0x17B + 0x180,
        _ => anim,
    }
}

/// The get-up for a ground tumble (`0x12DF48`).
fn get_up(anim: u16) -> u16 {
    match anim {
        0x16A..=0x173 => anim - 0x16A + 0x185,
        0x180..=0x183 => anim - 0x180 + 0x18B,
        _ => anim,
    }
}

/// The get-up for an air tumble (`0x12DE80`).
fn air_get_up(anim: u16) -> u16 {
    match anim {
        0x175..=0x17E => anim - 0x175 + 0x18F,
        _ => anim,
    }
}

/// The recover meter (`state+0x70`): it falls by 0.00417 a tick and each
/// press of the recover button adds 17.002617 × 0.016666668 (`0x49B29C`,
/// `0x49B2A8`; 8.001495 at difficulty 0, 34.002766 at 2, `0x49B2A0`,
/// `0x49B2A4`, by `Rider+0xB20`: a race plays at 1, the bragging rights'
/// fast recovery at 2), a little over 17/60: a rider tapping it to get up
/// stays at 1 or more a few ticks longer. At 1 the rider gets up.
const RECOVER_DECAY: f32 = 0.0041698627;
const RECOVER_PRESS: ([f32; 3], f32) = ([8.001_495, 17.002617, 34.002_766], 0.016666668);

/// What the crash state reads of the board each step: whether the tumble is
/// off the ground, the rider's speed (cm/s), the ground's normal and surface.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Under {
    pub airborne: bool,
    pub speed: f32,
    pub normal: Vec3,
    pub surface: u16,
    /// Past the finish (`Rider+0x470` running): counts as recovered.
    pub finished: bool,
    /// The hips bone's (`Rider+0x89C`, the model's root bone) place and
    /// rotation in the world as the last pose had them.
    pub root: Option<(Vec3, Quat)>,
    /// The board bone's place and rotation in the world as the last pose
    /// had them.
    pub board: Option<(Vec3, Quat)>,
    /// The anim controller's rate (`+0x1C`, [`crate::board::Anims::rate`]).
    pub anim_rate: f32,
}

/// A crash under way (`Board::crash`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Crash {
    pub phase: Phase,
    /// The anim playing on the rider's top layer, and seconds into its clip.
    pub anim: u16,
    pub time: f32,
    /// Its playback rate (the instance's `+0x90`).
    pub rate: f32,
    /// The anim controller's rate (`+0x1C`), which each anim started takes
    /// ([`crate::board::Anims::rate`]; nothing in the crash state
    /// changes it).
    pub controller: f32,
    /// Seconds to crossfade into it.
    pub fade: f32,
    pub recover: f32,
    /// How fast the body turns over as it tumbles (rad/s; the length of the
    /// tumble's spin vector, physics mode 2's `+0x30`).
    pub spin: f32,
    /// Got up (or sent back) recovered: by the recover button, or past the
    /// finish.
    pub recovered: bool,
    /// `rider_recover_bonus` (`0x10F280`) ran this step recovered, as the
    /// get-up or the reset starts (each phase passes its recovered flag:
    /// the meter full or past the finish): the meter gains 0.1 and
    /// "RECOVERED!" shows.
    pub bonus: bool,
    /// The anim reached its end (a loop came round) this step.
    ended: bool,
    /// Pending hit (`state+0x54`) and its velocity (`+0x60`), consumed by
    /// the phase on its next step. Object wall hits store post-response
    /// velocity (`0x105D98`); tumble touchdown stores its incoming velocity.
    pub(crate) impact: Option<Vec3>,
    /// The board has flown off on its own (`Rider+0x150`,
    /// `lost_board_launch`): at once in a category 0x16 crash (0x169), at
    /// the crash anim's end in a category 0x17 one (0x168), when the board
    /// flies off on its own ([`crate::board::LostBoard`]).
    pub board_lost: bool,
    /// The board's bone (`board_childg`, `Rider+0x8A4`) world place and
    /// rotation, saved with the root's (`crash_phase_anim`); and at a
    /// category 0x17 crash anim's end, the
    /// board's launch: its velocity, spin and transform.
    pub saved_board: Option<(Vec3, Quat)>,
    pub board_launch: Option<(Vec3, Vec3, (Vec3, Quat))>,
    /// The crash anim's share played (`+0x50`) and the hips bone's place
    /// and rotation in the world (`+0x10`, `+0x20`), saved while short of
    /// 0.95 of it (`crash_phase_anim`), which the tumble's spin is launched
    /// from.
    pub saved: Option<(f32, (Vec3, Quat))>,
    /// The recover difficulty (`Rider+0xB20`, the board's, set each step):
    /// which press the recover button adds.
    pub difficulty: u8,
}

impl Crash {
    /// A crash starting with anim `anim` (`0x10EB30`).
    pub fn new(anim: u16) -> Self {
        Self::at_rate(anim, 1.0)
    }

    /// Started with the anim controller at `controller` (`rider_crash`'s
    /// `anim_play_id`: the instance takes the controller's rate).
    pub fn at_rate(anim: u16, controller: f32) -> Self {
        let board_lost = clip(anim).is_some_and(|c| c.category == 0x16);
        Crash { phase: Phase::Crash, anim, time: 0.0, rate: controller, controller, fade: clip(anim).map_or(0.1, |c| c.blend), recover: 0.0, spin: 0.0, recovered: false, bonus: false, ended: false, impact: None, board_lost, saved: None, saved_board: None, board_launch: None, difficulty: 1 }
    }

    /// The anim's record.
    pub fn clip(&self) -> CrashClip {
        clip(self.anim).unwrap_or(CrashClip { clip: 415, frames: 15, looping: false, category: 27, blend: 0.1 })
    }

    fn category(&self) -> u8 {
        self.clip().category
    }

    /// The sliding tumbles and their touchdowns (categories 0x1D, 0x19),
    /// which the state checks every step rather than at a loop's end.
    pub fn sliding(&self) -> bool {
        matches!(self.category(), 29 | 25)
    }

    /// A rolling tumble (category 0x1C), whose get-up grunts
    /// (`crash_phase_ground` at `0x12D42C`).
    pub fn rolling(&self) -> bool {
        self.category() == 28
    }

    /// Starts `anim` from its beginning with its default blend, at the
    /// controller's rate.
    fn play(&mut self, anim: u16) {
        if anim != self.anim {
            *self = Crash { anim, time: 0.0, rate: self.controller, fade: clip(anim).map_or(0.1, |c| c.blend), ended: false, ..*self };
        }
    }

    /// Plays on by `dt`: a once anim holds at its end (ended from then on),
    /// a loop comes round (ended on that step).
    fn advance(&mut self, dt: f32) {
        let c = self.clip();
        let len = c.length();
        // Summed as the EE sums it (`anim_track_advance`).
        self.time = crate::fpu::add(self.time, crate::fpu::mul(self.rate, dt));
        self.ended = self.time >= len;
        if self.ended {
            self.time = if c.looping && len > 0.0 { self.time % len } else { len };
        }
    }

    /// The tumble's anim speed (`0x12E528`): a rolling tumble plays a loop
    /// per turn of the body, 0.5–2 times as fast as drawn, twice as fast once
    /// recovered; the others at their own pace.
    fn pace(&mut self) {
        let c = self.clip();
        self.rate = if self.sliding() {
            1.0
        } else if self.recover >= 1.0 {
            2.0
        } else {
            (self.spin * c.length() / TAU).clamp(0.5, 2.0)
        };
    }

    /// The game's crash object as a trace holds it, into this one
    /// (resyncing, `ssx3_race::replay`): the phase (`+0x00`), the recover meter
    /// (`+0x70`), the pending hit when the trace has it (`+0x54`, `+0x60`),
    /// and the anim with its time when the trace gives one (else the
    /// port's own go on).
    pub fn take_recorded(&mut self, phase: u32, recover: f32, hit: Option<Option<Vec3>>, anim: Option<(u16, f32)>) {
        self.phase = match phase {
            0 => Phase::Crash,
            1 => Phase::Air,
            2 => Phase::Ground,
            3 => Phase::GetUp,
            _ => Phase::Respawn,
        };
        self.recover = recover;
        if let Some(hit) = hit {
            self.impact = hit;
        }
        if let Some((anim, time)) = anim {
            if anim != self.anim {
                self.play(anim);
                self.ended = !self.clip().looping && time >= self.clip().length();
            }
            self.time = time;
        }
    }

    /// `rider_hit_wall` (`0x105D98`): latest hit replaces flag and velocity.
    pub(crate) fn record_hit(&mut self, velocity: Vec3) {
        self.impact = Some(velocity);
    }

    /// A step of the crash state (`state_crash`, before the tumble's
    /// physics): the recover meter and the phase, on the anim as the last
    /// pose left it; then the anim plays on, as the tick's pose plays it (so
    /// a crash started in a post-step first plays on the next tick). The
    /// touchdown's response may set the velocity `vel`.
    pub(crate) fn step(&mut self, press: bool, under: &Under, vel: &mut Vec3, dt: f32) -> Outcome {
        let out = self.step_phase(press, under, vel, dt);
        self.advance(dt);
        out
    }

    fn step_phase(&mut self, press: bool, under: &Under, vel: &mut Vec3, dt: f32) -> Outcome {
        let Under { airborne, speed, normal, surface, finished, root, board, anim_rate } = *under;
        self.controller = anim_rate;
        self.bonus = false;
        let ticks = dt * 60.0;
        if self.phase != Phase::GetUp {
            self.recover = crate::fpu::add(self.recover, -RECOVER_DECAY * ticks).max(0.0);
            if press {
                let rate = RECOVER_PRESS.0[usize::from(self.difficulty).min(2)];
                self.recover = crate::fpu::add(self.recover, crate::fpu::mul(rate, RECOVER_PRESS.1));
            }
        }
        // Recovered: the meter full, or past the finish (`+0x470` ≥ 0).
        let recovered = self.recover >= 1.0 || finished;
        // Lying still: anim 0x19A, 0x199 without the board (`crash_lie_still`).
        let still = if self.board_lost { 0x199 } else { 0x19A };
        match self.phase {
            Phase::Crash => {
                // The tumble keeps the slide's velocity (`phys_tumble_launch`
                // takes the rider's own) and turns at the root bone's turn
                // over the crash anim's last part (`crash_phase_anim`: its
                // rotation saved while short of 0.95 of the clip, then the
                // spin 2 × vec((q − q_saved) ⊗ q*) × rate / the time between;
                // its length is what the tumble reads).
                // The phase as `0x3127D8` takes it (time ÷ length by `div.s`).
                let length = self.clip().length();
                let phase_now = crate::fpu::fdiv(self.time, length);
                // The turn since the save as `crash_phase_anim` takes it
                // (`0x12CDA4`–`0x12CED0`): f = rate ÷ ((phase − saved) ×
                // length), the spin vec((q − q_saved) ⊗ q̄) × (f + f).
                let turn = |q: Quat, was: Quat, f: f32| {
                    use crate::fpu::{fadd, quat_mul, scale3, sub};
                    let (q, was) = (glam::Vec4::from(q), glam::Vec4::from(was));
                    let d = glam::Vec4::new(sub(q.x, was.x), sub(q.y, was.y), sub(q.z, was.z), sub(q.w, was.w));
                    let w = quat_mul(d, glam::Vec4::new(-q.x, -q.y, -q.z, q.w));
                    scale3(w.truncate(), fadd(f, f))
                };
                let factor = |saved: f32| crate::fpu::fdiv(self.rate, crate::fpu::mul(crate::fpu::fsub(phase_now, saved), length));
                if !self.ended {
                    let phase = phase_now;
                    if phase < 0.95 && let Some(q) = root {
                        self.saved = Some((phase, q));
                        self.saved_board = board.or(self.saved_board);
                    }
                } else {
                    // A category 0x17 crash (0x168) loses the board now:
                    // it flies off with its bone's world motion since the
                    // save (`lost_board_launch`), the displacement × the
                    // anim controller's rate (`+0x1C`) and the turn, over
                    // the time between, as the rider's spin.
                    if self.category() == 0x17
                        && let (Some((phase, _)), Some(was), Some(now)) = (self.saved, self.saved_board, board)
                        && phase < 1.0
                    {
                        use crate::fpu::{scale3, sub3};
                        let f = factor(phase);
                        self.board_launch = Some((scale3(scale3(sub3(now.0, was.0), anim_rate), f), turn(now.1, was.1, f), now));
                    }
                    self.board_lost |= self.category() == 0x17;
                    self.spin = match (self.saved, root) {
                        (Some((phase, was)), Some(q)) if phase < 1.0 => crate::fpu::vlen(turn(q.1, was.1, factor(phase))),
                        _ => speed * 0.0125,
                    };
                    // `phys_tumble_launch` with the rider's own velocity:
                    // on the ground its part along the normal taken away,
                    // in VU0's arithmetic (`0x136E14`–`0x136E64`).
                    if !airborne {
                        use crate::fpu::{dot3, scale3, sub3};
                        *vel = sub3(*vel, scale3(normal, dot3(normal, *vel)));
                    }
                    let next = tumble(self.anim, airborne);
                    self.play(next);
                    self.phase = if airborne { Phase::Air } else { Phase::Ground };
                    self.pace();
                }
            }
            Phase::Air => {
                self.pace();
                if let Some(imp) = self.impact.take() {
                    if !airborne {
                        // Straight down on to flat ground: lie still and go
                        // back to the course.
                        if normal.z > 0.9 && imp.dot(normal) < -0.9 * imp.length() {
                            self.play(still);
                            *vel = normal * vel.dot(normal);
                            self.phase = Phase::Respawn;
                        } else {
                            if self.sliding() {
                                self.play(touchdown(self.anim));
                            } else {
                                // On along the ground at the same point of the loop.
                                // `crash_tumble_to_ground` (`0x12DD98`) paces
                                // the anim it starts (`0x12DE68`), so it plays
                                // on at the tumble's pace from this tick, not
                                // the controller's rate.
                                let at = self.time / self.clip().length().max(1e-3);
                                let was = self.anim;
                                self.play(to_ground(self.anim, self.board_lost));
                                self.time = at * self.clip().length();
                                if self.anim != was {
                                    self.pace();
                                }
                            }
                            self.phase = Phase::Ground;
                        }
                    }
                    return Outcome::Down;
                }
                if !self.ended && !self.sliding() {
                    return Outcome::Down;
                }
                if recovered {
                    self.recovered = true;
                    // `rider_recover_bonus`, then the get-up in the air.
                    self.bonus = recovered;
                    // Without the board no getting up: back to the path.
                    if self.board_lost {
                        return Outcome::Respawn;
                    }
                    self.play(air_get_up(self.anim));
                    self.phase = Phase::GetUp;
                } else if !airborne {
                    self.play(to_ground(self.anim, self.board_lost));
                    self.phase = Phase::Ground;
                    self.pace();
                }
            }
            Phase::Ground => {
                self.pace();
                if self.impact.take().is_some() {
                    return Outcome::Down;
                }
                // Without the board, slow: lie still (`crash_phase_ground`).
                if self.board_lost && speed < 27.777779 {
                    self.play(still);
                    self.phase = Phase::Respawn;
                    return Outcome::Down;
                }
                if !self.ended && !self.sliding() {
                    return Outcome::Down;
                }
                let stop = if self.category() == 28 { 1666.6667 } else { 694.44446 };
                if (self.board_lost || speed >= stop) && !recovered {
                    if airborne {
                        self.play(to_air(self.anim, self.board_lost));
                        self.phase = Phase::Air;
                        self.pace();
                    } else if self.ended {
                        self.play(to_ground(self.anim, self.board_lost));
                        self.pace();
                    }
                    return Outcome::Down;
                }
                // Surface 18, or without the board: no getting up, back to
                // the path once recovered (`rider_reset_to_path`, kind 3).
                if surface == 18 || self.board_lost {
                    if recovered {
                        self.recovered = true;
                        self.bonus = recovered;
                        return Outcome::Respawn;
                    }
                    if speed < 277.77777 {
                        self.play(still);
                        self.phase = Phase::Respawn;
                    }
                    return Outcome::Down;
                }
                self.recovered = recovered;
                // `rider_recover_bonus`, then the get-up.
                self.bonus = recovered;
                self.play(get_up(self.anim));
                self.phase = Phase::GetUp;
            }
            Phase::GetUp => {
                // `crash_phase_get_up` (`0x12D848`) clears the hit before
                // checking the anim end; it does not postpone getting up.
                self.impact = None;
                if self.ended {
                    return if airborne { Outcome::Air } else { Outcome::Ride };
                }
            }
            Phase::Respawn => {
                if self.ended || recovered {
                    self.recovered = recovered;
                    self.bonus = recovered;
                    return Outcome::Respawn;
                }
            }
        }
        Outcome::Down
    }

    /// Whether a rolling tumble's ground drag should stop it sooner: the
    /// sliding tumbles, below 1,111 cm/s (and a rider without its board,
    /// which the board knows, `Board::lost_board`).
    pub(crate) fn brakes(&self) -> bool {
        self.sliding()
    }
}

/// The rider's axes as `air_touchdown` and the wall hit read them: side,
/// forward and up. The wall hit (`rider_hit_wall`) reads the drawn rider's
/// matrix (`Rider+0x160`–`+0x180`, the lean's tilt in it, [`Axes::model`]).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Axes {
    pub side: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
}

impl Axes {
    /// The board's frame (`heading`, `normal`) turned by the drawn spin about
    /// its up and the flip (positive: a front flip, the nose going down)
    /// about its side.
    ///
    /// The flip's axis is the side turned toward the forward by the air
    /// state's diagonal `share` (`air_apply_rotation`, `0x134DD0`:
    /// normalize(Y·share − X·(1 − share)) in the frame's X side, Y forward,
    /// the flip about it): 0 flips about the side, 1 rolls about the forward.
    pub fn drawn(heading: Vec3, normal: Vec3, spin: f32, flip: f32, share: f32) -> Self {
        // Square to the up, as the game's frame (one rotation, `+0x120`)
        // always is: the heading rides square to the ground's normal, which
        // the board's up only eases toward.
        let heading = (heading - normal * heading.dot(normal)).normalize_or(heading);
        let forward = Quat::from_axis_angle(normal, -spin) * heading;
        let side = forward.cross(normal).normalize_or(Vec3::X);
        let axis = (forward * share - side * (1.0 - share)).normalize_or(-side);
        let q = Quat::from_axis_angle(axis, flip);
        Axes { side: q * side, forward: q * forward, up: q * normal }
    }

    /// The drawn rider's matrix (`Rider+0x160`–`+0x180`,
    /// [`crate::board::Posed::model_rot`]).
    pub fn model(q: Quat) -> Self {
        Axes { side: q * Vec3::X, forward: q * Vec3::Y, up: q * Vec3::Z }
    }
}

/// The crash anim for a knock past 600 cm/s (`rider_knock`, `0x107E70`, its
/// own choice): by which of the drawn rider's axes (`Rider+0x160`–`+0x180`)
/// the knock's direction lies along most. Forward: along it 0x14A or 0x14B
/// on the draw's low bit; against it 0x14E, 0x14F, 0x151, 0x14D, 0x150 by
/// the draw % 6 above 2,222.2 cm/s, else % 3. Up: 0x14B. Side: 0x148, or
/// 0x149 against it.
pub fn knock_anim(axes: &Axes, dir: Vec3, speed: f32, rand: &mut Rand) -> u16 {
    let (s, f, u) = (axes.side.dot(dir), axes.forward.dot(dir), axes.up.dot(dir));
    if s.abs() < f.abs() && u.abs() < f.abs() {
        if f < 0.0 {
            let r = rand.draw() % if speed > 2222.2222 { 6 } else { 3 };
            [0x14E, 0x14F, 0x151, 0x14D, 0x150, 0x150][r as usize]
        } else if rand.draw() & 1 == 0 {
            0x14A
        } else {
            0x14B
        }
    } else if s.abs() < u.abs() && f.abs() < u.abs() {
        0x14B
    } else if s < 0.0 {
        0x149
    } else {
        0x148
    }
}

/// The crash anim for a landing that crashes (`air_touchdown`), with the
/// ground normal `n`, at `speed`: by which of the rider's axes meets the
/// ground most. Its forward: 0x162 nose first, 0x163 tail first; its up:
/// 0x15E on its head, or upright (a grab not let go in time) 0x160 or 0x161
/// at random, and above 2,222 cm/s 0x15F as often as both; its side: 0x164,
/// 0x165.
pub fn landing_anim(axes: &Axes, n: Vec3, speed: f32, rand: &mut Rand) -> u16 {
    let (s, f, u) = (axes.side.dot(n), axes.forward.dot(n), axes.up.dot(n));
    if f.abs() > s.abs() && f.abs() > u.abs() {
        if f < 0.0 { 0x162 } else { 0x163 }
    } else if u.abs() > s.abs() && u.abs() > f.abs() {
        if u < 0.0 {
            0x15E
        } else {
            match rand.draw() & if speed > 2222.2222 { 3 } else { 1 } {
                0 => 0x160,
                1 => 0x161,
                _ => 0x15F,
            }
        }
    } else if s < 0.0 {
        0x165
    } else {
        0x164
    }
}

/// What a grab on the rider's top layer means to a wall hit in the air.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Grabbing {
    No,
    /// A grab's start or tweak (categories 0x12–0x13).
    Grab,
    /// An Uber (0x14–0x15): any crash is its own, 0x169.
    Uber,
}

/// A hit on a wall: its normal, the speed into it (cm/s), and the contact's
/// height above the rider's feet along its up (cm).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Hit {
    pub normal: Vec3,
    pub into: f32,
    pub height: f32,
}

/// The crash anim, if any, for a hit on a wall (`0x105D98`, the collision
/// response; none below the thresholds, when the rider bounces off,
/// `0x108388`), at the rider's `speed`. On the ground (by the dominant axis, the threshold scaled by
/// f = up.z + 1 − |n.z| within 0.2–1.4, the frame's up, `up_z`, `+0x1C8`): forward beyond 1,388.9·f, backing
/// into it 0x14A/0x14B, nose first 0x14C low and fast, else 0x14D–0x151 at
/// random; side beyond 2,083.2·f 0x148/0x149. In the air (walls with
/// n.z ≤ 0.8): forward beyond 416.5 likewise (0x154/0x155; 0x156; 0x157–0x15B);
/// up: on its head 0x15E, upright in a grab 0x15F; side beyond 833.3
/// 0x152/0x153.
pub fn wall_anim(axes: &Axes, up_z: f32, hit: &Hit, speed: f32, airborne: bool, grabbing: Grabbing, rand: &mut Rand) -> Option<u16> {
    let Hit { normal: n, into, height } = *hit;
    let (s, f, u) = (axes.side.dot(n), axes.forward.dot(n), axes.up.dot(n));
    let forward = f.abs() > s.abs() && f.abs() > u.abs();
    let up = !forward && u.abs() > s.abs() && u.abs() > f.abs();
    let fast = speed > 2222.2222;
    let pick = |r: u32, choices: [u16; 6]| choices[(r % if fast { 6 } else { 3 }) as usize];
    let anim = if airborne {
        if n.z > 0.8 {
            // A floor (`rider_hit_wall`, `0x106414`; no speed needed): an
            // Uber 0x169; else by the dominant axis, forward 0x163 (0x162
            // against it), up 0x15E upside down or 0x15F in a grab's start
            // or tweak (none upright otherwise), side 0x164 (0x165).
            return if grabbing == Grabbing::Uber {
                Some(0x169)
            } else if forward {
                Some(if f < 0.0 { 0x162 } else { 0x163 })
            } else if up {
                if u < 0.0 {
                    Some(0x15E)
                } else {
                    (grabbing == Grabbing::Grab).then_some(0x15F)
                }
            } else {
                Some(if s < 0.0 { 0x165 } else { 0x164 })
            };
        }
        if forward {
            if into <= 416.532 {
                None
            } else if f >= 0.0 {
                Some(if rand.draw() & 1 == 0 { 0x154 } else { 0x155 })
            } else if height < 60.0 && fast {
                Some(0x156)
            } else {
                Some(pick(rand.draw(), [0x15B, 0x157, 0x158, 0x15A, 0x159, 0x159]))
            }
        } else if up {
            if u < 0.0 {
                Some(0x15E)
            } else if grabbing != Grabbing::No {
                Some(0x15F)
            } else {
                None
            }
        } else if into > 833.33765 {
            Some(if s < 0.0 { 0x153 } else { 0x152 })
        } else {
            None
        }
    } else {
        let k = (up_z + 1.0 - n.z.abs()).clamp(0.2, 1.4);
        if forward {
            if into <= k * 1388.8809 {
                None
            } else if f >= 0.0 {
                Some(if rand.draw() & 1 == 0 { 0x14A } else { 0x14B })
            } else if height < 60.0 && fast {
                Some(0x14C)
            } else {
                Some(pick(rand.draw(), [0x14E, 0x14F, 0x151, 0x14D, 0x150, 0x150]))
            }
        } else if !up && into > k * 2083.2273 {
            Some(if s < 0.0 { 0x149 } else { 0x148 })
        } else {
            None
        }
    };
    anim.map(|a| if airborne && grabbing == Grabbing::Uber { 0x169 } else { a })
}

#[cfg(test)]
mod tests {
    #[test]
    fn boardless_launches_and_tumbles_use_the_air_and_ground_no_board_ids() {
        for start in [0x168, 0x169, 0x148] {
            for airborne in [false, true] {
                let mut c = Crash::new(start);
                let mut v = Vec3::X * 2000.0;
                let under = Under { airborne, speed: v.length(), normal: Vec3::Z, surface: 0, finished: false, root: None, board: None, anim_rate: 1.0 };
                c.ended = true;
                c.step_phase(false, &under, &mut v, crate::board::DT);
                let lost = start != 0x148;
                assert_eq!(c.board_lost, lost);
                let (ground, air) = if lost { (0x174, 0x17F) } else { (0x16A, 0x175) };
                assert_eq!(c.anim, if airborne { air } else { ground });
                assert_eq!(c.phase, if airborne { Phase::Air } else { Phase::Ground });
                for now_airborne in [!airborne, airborne, !airborne] {
                    // Rolling board-retained tumbles check at their loop's
                    // end; board-less sliding tumbles check every tick.
                    c.ended = true;
                    c.step_phase(false, &Under { airborne: now_airborne, ..under }, &mut v, crate::board::DT);
                    assert_eq!(c.anim, if now_airborne { air } else { ground });
                    assert_eq!(c.phase, if now_airborne { Phase::Air } else { Phase::Ground });
                    assert!(c.impact.is_none() && !c.recovered && !c.bonus);
                }
            }
        }
        // The lost-board flag overrides the old animation ID; retained
        // boards keep the source switch's fall-through for these IDs.
        assert_eq!(to_air(0x184, true), 0x17F);
        assert_eq!(to_ground(0x17F, true), 0x174);
        assert_eq!(to_air(0x174, false), 0x174);
        assert_eq!(to_ground(0x17F, false), 0x17F);
    }

    use super::*;

    fn ground_step(c: &mut Crash, press: bool, speed: f32) -> Outcome {
        let mut v = Vec3::X * speed;
        c.step(press, &Under { airborne: false, speed, normal: Vec3::Z, surface: 0, finished: false, root: None, board: None, anim_rate: 1.0 }, &mut v, 1.0 / 60.0)
    }

    #[test]
    fn a_tumble_hit_is_consumed_before_air_and_ground_recovery() {
        let under = Under { airborne: true, speed: 500.0, normal: Vec3::Z, surface: 0, finished: true, root: None, board: None, anim_rate: 1.0 };
        for phase in [Phase::Air, Phase::Ground] {
            let mut c = Crash::new(0x15E);
            c.phase = phase;
            c.anim = if phase == Phase::Air { 0x175 } else { 0x16A };
            c.ended = true;
            c.record_hit(Vec3::X * 200.0);
            let mut v = Vec3::X * 500.0;
            let state = Under { airborne: phase == Phase::Air, ..under };
            assert_eq!(c.step_phase(false, &state, &mut v, 1.0 / 60.0), Outcome::Down);
            assert_eq!(c.phase, phase);
            assert!(c.impact.is_none());
            c.step_phase(false, &state, &mut v, 1.0 / 60.0);
            assert_eq!(c.phase, Phase::GetUp);
        }
    }

    #[test]
    fn an_air_hit_uses_the_saved_velocity_when_the_tumble_is_now_grounded() {
        let mut c = Crash::new(0x15E);
        c.phase = Phase::Air;
        c.anim = 0x175;
        c.record_hit(-Vec3::Z * 1000.0);
        // Current horizontal velocity must not replace the saved hit's
        // straight-down direction when selecting the lie-still response.
        let mut v = Vec3::X * 500.0;
        let under = Under { airborne: false, speed: v.length(), normal: Vec3::Z, surface: 0, finished: false, root: None, board: None, anim_rate: 1.0 };
        c.step_phase(false, &under, &mut v, 1.0 / 60.0);
        assert_eq!(c.phase, Phase::Respawn);
        assert_eq!(v, Vec3::ZERO);
        assert!(c.impact.is_none());
    }

    #[test]
    fn a_get_up_hit_clears_without_delaying_the_anim_end() {
        let mut c = Crash::new(0x15E);
        c.phase = Phase::GetUp;
        c.ended = true;
        c.record_hit(Vec3::X * 200.0);
        let mut v = Vec3::X * 500.0;
        let under = Under { airborne: false, speed: v.length(), normal: Vec3::Z, surface: 0, finished: false, root: None, board: None, anim_rate: 1.0 };
        assert_eq!(c.step_phase(false, &under, &mut v, 1.0 / 60.0), Outcome::Ride);
        assert!(c.impact.is_none());
    }

    #[test]
    fn a_crash_plays_out_tumbles_until_slow_and_gets_up() {
        let mut c = Crash::new(0x15C);
        // The crash anim: 15 frames.
        let mut steps = 0;
        while c.phase == Phase::Crash {
            assert_eq!(ground_step(&mut c, false, 2000.0), Outcome::Down);
            steps += 1;
        }
        assert!((29..=30).contains(&steps), "{steps}");
        assert_eq!((c.phase, c.anim), (Phase::Ground, 0x170));
        // A sliding tumble gets up as soon as it's below 694 cm/s.
        assert_eq!(ground_step(&mut c, false, 800.0), Outcome::Down);
        assert_eq!(c.phase, Phase::Ground);
        ground_step(&mut c, false, 600.0);
        assert_eq!((c.phase, c.anim, c.recovered), (Phase::GetUp, 0x18B, false));
        // Its get-up runs 50 frames, then the rider rides.
        let mut steps = 0;
        while ground_step(&mut c, false, 600.0) == Outcome::Down {
            steps += 1;
        }
        assert!((97..=99).contains(&steps), "{steps}");
    }

    /// Crash 0x168 throws the board off at its anim's end with the board
    /// bone's motion since the save: its move × the controller's rate ×
    /// the instance's rate / the time between (`crash_phase_anim`); the
    /// crash anim takes the controller's rate as it starts.
    #[test]
    fn crash_0x168_throws_the_board_by_the_controllers_rate() {
        let launch = |controller: f32| {
            let mut c = Crash::at_rate(0x168, controller);
            assert_eq!(c.rate, controller);
            let mut v = Vec3::X * 1000.0;
            let mut step = 0;
            while c.phase == Phase::Crash {
                // The board bone runs 1 cm a tick along x.
                let board = Some((Vec3::new(step as f32, 0.0, 0.0), Quat::IDENTITY));
                c.step(false, &Under { airborne: false, speed: 1000.0, normal: Vec3::Z, surface: 0, finished: false, root: Some((Vec3::ZERO, Quat::IDENTITY)), board, anim_rate: controller }, &mut v, 1.0 / 60.0);
                step += 1;
                assert!(step < 400);
            }
            c.board_launch.map(|(vel, _, _)| vel.x).unwrap()
        };
        let (one, two) = (launch(1.0), launch(2.0));
        // At twice the rate the anim runs twice as fast (the bone's move
        // over half the ticks, its rate's factor making it up) and the
        // controller's rate doubles the move.
        assert!(one > 30.0, "{one}");
        assert!((two / one - 2.0).abs() < 0.1, "{one} {two}");
    }

    #[test]
    fn tapping_the_button_gets_the_rider_up_at_speed() {
        // A rolling tumble checks at the end of each loop, so the taps
        // must keep the meter full till then.
        let mut c = Crash::new(0x15E);
        let mut steps = 0;
        while c.phase != Phase::GetUp {
            ground_step(&mut c, steps % 8 == 0, 3000.0);
            steps += 1;
            assert!(steps < 200);
        }
        assert!(c.recovered);
        assert_eq!(c.anim, get_up(0x16C));
        // The bonus as the get-up starts (`rider_recover_bonus`), not at
        // its end.
        assert!(c.bonus);
        ground_step(&mut c, false, 3000.0);
        assert!(!c.bonus && c.phase == Phase::GetUp);
        // Without them it rolls on.
        let mut c = Crash::new(0x15E);
        for _ in 0..300 {
            ground_step(&mut c, false, 3000.0);
        }
        assert_eq!(c.phase, Phase::Ground);
    }

    #[test]
    fn landing_anims_follow_the_axis_that_meets_the_ground() {
        let n = Vec3::Z;
        let at = |flip: f32| landing_anim(&Axes::drawn(Vec3::X, n, 0.0, flip, 0.0), n, 1000.0, &mut Rand::default());
        assert_eq!(at(1.2), 0x162);
        assert_eq!(at(-1.2), 0x163);
        assert_eq!(at(3.0), 0x15E);
        // Upright, one of two at random.
        assert!([0x160, 0x161].contains(&at(0.0)));
    }

    #[test]
    fn hard_wall_hits_crash_and_soft_ones_bounce() {
        let axes = Axes::drawn(Vec3::X, Vec3::Z, 0.0, 0.0, 0.0);
        let hit = |normal, into| Hit { normal, into, height: 90.0 };
        let wall = Vec3::NEG_X;
        // Upright on flat ground into an upright wall: f = 1.4.
        let r = &mut Rand::default();
        assert_eq!(wall_anim(&axes, 1.0, &hit(wall, 1900.0), 2000.0, false, Grabbing::No, r), None);
        // Nose first: one of the forward crashes at random.
        assert!(wall_anim(&axes, 1.0, &hit(wall, 2000.0), 2000.0, false, Grabbing::No, r).is_some_and(|a| [0x14E, 0x14F, 0x151, 0x14D, 0x150].contains(&a)));
        assert_eq!(wall_anim(&axes, 1.0, &hit(Vec3::Y, 2000.0), 2000.0, false, Grabbing::No, r), None);
        // The wall on the right (the side axis points right).
        assert_eq!(wall_anim(&axes, 1.0, &hit(Vec3::Y, 3000.0), 2000.0, false, Grabbing::No, r), Some(0x149));
        // In the air far less is enough, and an Uber has its own.
        assert_eq!(wall_anim(&axes, 1.0, &hit(wall, 500.0), 1000.0, true, Grabbing::Uber, r), Some(0x169));
    }
}
