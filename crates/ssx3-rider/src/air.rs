//! The rider's rotation in the air, as the game's air state turns it
//! (`state_air_input`, `0x133308`; `docs/code/tricks.md`, *Spins and flips*):
//! a press of the D-pad starts a spin by half turns or a flip by whole turns,
//! holding it on extends the rotation, letting go finishes it, and the stick
//! adds an adjustment of up to 100°. The prewind charged in the crouch
//! (`state_crouch_input`, `0x12E9B8`) starts the rotation at the takeoff,
//! faster the longer it was held.
//!
//! The rotation is drawn only (the physics doesn't turn); the landing bakes
//! the spin into the board's heading, as the air state's exit does
//! (`0x134CB0`).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::lean::{Smoothed, approach};
use crate::stats::Stats;

/// Spin and flip speeds (rad/s) of a rotation started in the air.
const SPIN_SPEED: f32 = 4.4996614;
const FLIP_SPEED: f32 = 2.9997745;
/// Each half turn of spin beyond a whole one, and each flip beyond the first,
/// slows the rotation by these, down to [`SLOWEST`].
const SPIN_SLOWING: f32 = 0.79995173;
const FLIP_SLOWING: f32 = 0.6399228;
const SLOWEST: f32 = 2.9995594;
/// A rotation's steps as the file holds them (`gp−0x734C`, `gp−0x7344`,
/// `gp−0x74E4` …): π and 2π each a float above (0x40490FDC, 0x40C90FDC),
/// which the targets add up.
const HALF_TURN: f32 = f32::from_bits(0x4049_0FDC);
const TURN: f32 = f32::from_bits(0x40C9_0FDC);
/// The eighth turn the air state measures by (`gp+0x1C20`, `+0x1C3C`, set
/// by `riding_tables_init` from `gp−0x6E5C`; `air_diagonal_share`'s
/// `gp−0x7364`): 0x3F490FDC, a float above π/4.
const EIGHTH_TURN: f32 = f32::from_bits(0x3F49_0FDC);
/// From the takeoff (`0x133128`): the prewind's size × this, at least
/// [`SPIN_SPEED`]; a flip turns at two thirds of it.
const PREWIND_SPEED: f32 = 7.000385;
const PREWIND_FLIP: f32 = 0.666_666_7;
/// Pressing against the rotation slows it to this (rad/s), less with the stat.
const AGAINST: f32 = 2.0001318;
/// Let go (and nothing else held), a rotation finishes at least this fast:
/// 7.5 rad/s near its end, 5 a whole turn away.
const FINISH_NEAR: f32 = 7.500269;
const FINISH_FAR: f32 = 4.9999924;
/// A rotation has started once it's turned 5° from its start.
const STARTED: f32 = 0.087266475;
/// Holding the direction this long (s) adds a rotation on the other axis.
const ADD_AFTER: f32 = 0.2;
/// Let go this long (s), a rotation settles on the nearest whole step within 45°.
const SETTLE_AFTER: f32 = 0.3;
/// The stick's adjustment: up to 100° either way, a forward flip to 45°.
const ADJUST: f32 = 1.7453294;
/// The flip's adjustment with `BoardPress` held: 20° either way
/// (`gp+0x1C30`, from `gp−0x6E4C` in `riding_tables_init`).
const PRESS_ADJUST: f32 = 0.3490659;

/// The board press the air state keeps (`state_air_input`, `0x133598`:
/// `Rider+0x330` cleared each tick, then set while `BoardPress` is held,
/// `press` its pad field −1, 0 or 1): 2, the tail, when the flip's
/// adjustment as the last tick left it (`+0x2C`) is negative, or 0 with
/// the stick pressing down; otherwise 1, the nose. A touchdown with it
/// lands into the press.
pub fn press_side(press: i8, flip_adjust: f32) -> u8 {
    match press {
        0 => 0,
        _ if flip_adjust < 0.0 || flip_adjust == 0.0 && press < 0 => 2,
        _ => 1,
    }
}

/// `BoardPress` as the air state's pad word holds it (`player_make_input`,
/// word 1 bits 18–19): −1 below −0.5, 1 above 0.5, else 0.
pub fn press_field(press: f32) -> i8 {
    if press < -0.5 {
        -1
    } else if press > 0.5 {
        1
    } else {
        0
    }
}
/// The stick's dead zone.
const STICK_DEAD: f32 = 0.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Phase {
    /// Started, within 5° of the start: let go now and it turns back.
    Starting,
    /// Turning; holding the direction on extends it.
    Turning,
    /// Let go: finishing on the target.
    Settling,
    /// No rotation under way.
    #[default]
    Idle,
}

/// The air controls: the D-pad's spin (right positive) and flip (up
/// positive, a front flip), and the stick's adjustment (`AirAdjRotLR`,
/// `AirAdjRotFB`), each −1 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AirControls {
    pub spin: f32,
    pub flip: f32,
    pub adjust: [f32; 2],
    /// A trick boost runs (`Rider+0x2EC`): the rates doubled (× 1.99975,
    /// `state_air_input`) and the times halved (× 0.50006, `0x135CB0`).
    pub boosted: bool,
    /// `BoardPress` held: the flip's adjustment goes to 20° at most.
    pub press: bool,
}

/// The air state's rotation; arrays are [spin, flip], angles in radians.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Rotation {
    pub phase: Phase,
    /// The rotation under way: its target (spin by half turns, flip by whole
    /// ones) and how far it has turned (state `+0x14`/`+0x10`, `+0x1C`/`+0x18`).
    target: [f32; 2],
    angle: [f32; 2],
    /// Turned this jump by the rotations (`+0x20`, `+0x24`); with the
    /// adjustment, the drawn rotation.
    turned: [f32; 2],
    /// The stick's adjustment (`+0x28`, `+0x2C`).
    pub adjust: [f32; 2],
    /// The rotation under way's whole turn with the adjustment's part, which
    /// the trick scores (`+0x30`, `+0x34`).
    pub piece: [f32; 2],
    /// Its speed (`+0x38`, `+0x3C`), and the rate it turns at this step
    /// (`Rider+0x2DC`, `+0x2E0`).
    speed: [f32; 2],
    pub rate: [f32; 2],
    /// Its last step's trick boost ([`AirControls::boosted`]).
    boosted: bool,
    /// How long each direction has been held, and how long since the D-pad
    /// was let go (`+0x48`, `+0x4C`, `+0x54`).
    held: [f32; 2],
    idle: f32,
    /// The state's sub-state (`+0x00`): after a prewound takeoff the stick
    /// drives the rotation as the D-pad does, until it's let go a while;
    /// grabbing; or neither. (The game's late spin, a button the control map
    /// never sets, isn't transcribed.)
    stick_turns: bool,
    /// A rotation added on a second axis, or a grab, while turning (`+0x44`):
    /// the anims may go on to the turning loop.
    extended: bool,
    /// The phase at the start of the step, and the D-pad as the step used it.
    before: Phase,
    input: [f32; 2],
    /// Whether the last step turned the rider round at a wall.
    pub walled: bool,
    /// The adjustment's share of 100° by axis, smoothed (`Rider+0x298`,
    /// `+0x28C`): the anims' tilt.
    shares: [Smoothed; 2],
    /// How far the drawn flip's axis has turned from the side toward the
    /// forward (`+0x40`, [`crate::crash::Axes::drawn`]): set at the takeoff
    /// from the rates, then eased toward their diagonal share.
    pub share: f32,
    /// The rider's stats, for the spin stat the rates and times read
    /// (`0x1495A8`), set from the board each step.
    pub stats: Stats,
}

impl Rotation {
    /// The game's air state as a trace recorded it ([`Rotation::recorded`]'s
    /// order), to resync from (the rest kept).
    pub fn take_recorded(&mut self, g: &[f32; 13]) {
        self.phase = match g[1] as i32 {
            0 => Phase::Starting,
            1 => Phase::Turning,
            2 => Phase::Settling,
            _ => Phase::default(),
        };
        if g[0] < 2.0 {
            self.stick_turns = g[0] == 1.0;
        }
        (self.target, self.angle) = ([g[3], g[2]], [g[5], g[4]]);
        (self.turned, self.adjust, self.speed) = ([g[6], g[7]], [g[8], g[9]], [g[10], g[11]]);
        self.share = g[12];
    }

    /// The air state's fields as a trace records them (`machine+0x230`:
    /// the sub-state as far as the rotation holds it, 1 with the stick
    /// turning, else 0; the phase, 0 starting, 1 turning, 2 settling, 3
    /// idle; the targets and angles flip then spin, `+0x10`–`+0x1C`; turned,
    /// the adjustment and the speeds spin then flip, `+0x20`–`+0x3C`; the
    /// diagonal share, `+0x40`), by name, for comparing.
    pub fn recorded(&self) -> [(&'static str, f32); 13] {
        let phase = match self.phase {
            Phase::Starting => 0.0,
            Phase::Turning => 1.0,
            Phase::Settling => 2.0,
            _ => 3.0,
        };
        [
            ("sub", f32::from(u8::from(self.stick_turns))),
            ("phase", phase),
            ("target flip", self.target[1]),
            ("target spin", self.target[0]),
            ("angle flip", self.angle[1]),
            ("angle spin", self.angle[0]),
            ("turned spin", self.turned[0]),
            ("turned flip", self.turned[1]),
            ("adjust spin", self.adjust[0]),
            ("adjust flip", self.adjust[1]),
            ("speed spin", self.speed[0]),
            ("speed flip", self.speed[1]),
            ("share", self.share),
        ]
    }

    /// How far the rotation under way has turned, [spin, flip] (the air
    /// state's `+0x1C`, `+0x18`): what the trick modifiers read.
    pub fn angle(&self) -> [f32; 2] {
        self.angle
    }

    /// The wall turn (`air_wall_turn`, `0x135BE0`): the rider's frame turns
    /// round, so the drawn spin gains a half turn and the flip runs the
    /// other way (its angle, target, turned and adjustment negated); the
    /// scored rotation (`+0x30`, `+0x34`) is untouched, so what the flip
    /// turns on to its negated target after it takes back from the score.
    pub fn wall_turn(&mut self) {
        // Op by op (`0x135C00`–`0x135C68`): s = turned + π, the whole turns
        // ⌊s × 0.15915494 + 0.5⌋ (`cvt.w.s`, less 1 when that rounded up)
        // × 2π taken off, by `add.s`, `mul.s`, `sub.s`.
        use crate::fpu::{fadd, fsub, mul};
        let s = fadd(self.turned[0], PI);
        let x = fadd(mul(s, 0.159_154_94), 0.5);
        let k = x as i32 as f32;
        let k = if x < k { fsub(k, 1.0) } else { k };
        self.turned[0] = fsub(s, mul(k, TAU));
        self.turned[1] = -self.turned[1];
        self.adjust[1] = -self.adjust[1];
        self.angle[1] = -self.angle[1];
        self.target[1] = -self.target[1];
    }

    /// The rotation at the takeoff from the crouch's prewind (`0x133128`):
    /// with one, the rotation starts at once, its speed growing with it.
    pub fn takeoff(prewind: [f32; 2]) -> Self {
        let mut r = Rotation { speed: [SPIN_SPEED; 2], ..Rotation::default() };
        if prewind == [0.0; 2] {
            return r;
        }
        r.phase = Phase::Starting;
        r.stick_turns = true;
        // In the EE's arithmetic (`0x1331DC`–`0x133250`).
        use crate::fpu::mul;
        let size = prewind[0].abs().max(prewind[1].abs());
        if prewind[0] != 0.0 {
            r.speed[0] = mul(size, PREWIND_SPEED).max(SPIN_SPEED);
            r.rate[0] = r.speed[0];
        }
        if prewind[1] != 0.0 {
            r.speed[1] = mul(mul(size, PREWIND_SPEED).max(SPIN_SPEED), PREWIND_FLIP);
            r.rate[1] = r.speed[1];
        }
        r.share = r.diagonal_share();
        r.start(prewind);
        r
    }

    /// The rotation at a new air state ([`Rotation::takeoff`]), the tilt's
    /// shares going on as they were: they are the rider's (`+0x28C`,
    /// `+0x298`), which `state_air_enter` (`0x133128`) leaves.
    pub fn restart(&mut self, prewind: [f32; 2]) {
        let shares = self.shares;
        *self = Rotation::takeoff(prewind);
        self.shares = shares;
    }

    /// After the state step: `rider_smooth_values` (`0x1211F8`) moves the
    /// tilt's shares on toward their last aim in every state (the air
    /// state's step only aims them; its exit aims them at 0,
    /// [`Rotation::exit_shares`]), and the next air's tilt starts from
    /// where they stand.
    pub fn smooth_shares(&mut self) {
        for s in &mut self.shares {
            s.step();
        }
    }

    /// No rotation, the tilt's shares kept: what a landing, crash or
    /// stall's end leaves of it (the rider's `+0x28C`/`+0x298` go on).
    pub fn kept(&self) -> Rotation {
        Rotation { shares: self.shares, ..Rotation::default() }
    }

    /// The air state's exit (`state_air_exit`, `0x134D00`–`0x134D10`): each
    /// share aimed at 0 at 0.016666668 a tick (gp−0x739C; their rates at
    /// `+0x290`, `+0x29C`, their targets at `+0x294`, `+0x2A0`), so after a
    /// landing the tilt eases back, and a fading tilt anim with it.
    pub fn exit_shares(&mut self) {
        for s in &mut self.shares {
            s.aim(0.0, 0.016_666_668);
        }
    }

    /// `rider_place` (`0x11D660`) clears the shares, their aims and rates.
    pub fn clear_shares(&mut self) {
        self.shares = [Smoothed::default(); 2];
    }

    /// `air_diagonal_share` (`0x135180`): from the rates, clamp(|(spin,
    /// flip)| × 0.1428493 − 0.3, 0, 0.7) × 1.4285715 × (1 − |atan2(|flip|,
    /// |spin|) − 45°| / 45°): 1 for a fast rotation along the diagonal. In
    /// the EE's arithmetic (the length by `sqrt.s`), op by op (`0x135180`).
    fn diagonal_share(&self) -> f32 {
        use crate::fpu::{fadd, fdiv, fsqrt, fsub, mul};
        let [s, f] = self.rate;
        let len = mul(fsqrt(fadd(mul(s, s), mul(f, f))), 0.142_849_3);
        let over = fsub(len, 0.3);
        let size = if 0.0 <= over { over.min(0.7) } else { 0.0 };
        let off = fdiv(fsub(crate::fpu::atan2(f.abs(), s.abs()), EIGHTH_TURN).abs(), EIGHTH_TURN);
        mul(mul(size, 1.428_571_5), fsub(1.0, off))
    }

    /// Each pose in the air (`air_apply_rotation`): the share moves toward
    /// the rates' diagonal by the gap × 0.033333335 (`gp−0x7384`).
    pub fn ease_share(&mut self) {
        let target = self.diagonal_share();
        self.share = crate::lean::approach(self.share, target, crate::fpu::mul(crate::fpu::fsub(self.share, target).abs(), 0.033_333_335));
    }

    /// The drawn rotation: turned and adjusted. The game draws the spin about
    /// the board's up, clockwise from above for a positive one, and the flip
    /// about its side turned toward the forward by [`Rotation::share`], the
    /// frame about the hips (`0x134DD0`, [`crate::crash::Axes::drawn`]).
    pub fn drawn(&self) -> [f32; 2] {
        // `air_apply_rotation` sums each by `add.s`.
        [crate::fpu::fadd(self.turned[0], self.adjust[0]), crate::fpu::fadd(self.turned[1], self.adjust[1])]
    }

    /// The spin the landing leaves on the ground (`state_air_exit`): the spin
    /// rate × 0.75, at more than 3π/2 rad/s 5π/2, more than π 3π/2, else π/2
    /// (none when not spinning), the way the spin was turning.
    pub fn landing_spin(&self) -> f32 {
        let r = self.rate[0] * 0.750038;
        let r = if r > 3.0 * FRAC_PI_2 {
            5.0 * FRAC_PI_2
        } else if r > PI {
            3.0 * FRAC_PI_2
        } else if r > 0.0 {
            FRAC_PI_2
        } else {
            0.0
        };
        if self.target[0] < self.angle[0] { -r } else { r }
    }

    /// By axis, the time (s) to finish the step under way and to turn one
    /// more, at the rotation's speed with the stat (`0x135CB0`, `0x135DB0`;
    /// halved while `Rider+0x2EC` runs).
    pub fn times(&self) -> [(f32, f32); 2] {
        let fast = self.stats.spin() * 0.50025916 + 1.0;
        let boost = if self.boosted { 0.500_062_47 } else { 1.0 };
        [(0, PI), (1, TAU)].map(|(i, step)| {
            let mut left = (self.angle[i] - self.target[i]).abs();
            if left > step {
                left -= step;
            }
            (left / self.speed[i] / fast * boost, step / self.speed[i] / fast * boost)
        })
    }

    /// A new rotation (`0x135B30`): a half turn of spin and a whole flip in
    /// the directions given, from wherever the adjustment had turned the
    /// rider (the angle and the turn each `add.s` the adjustment).
    fn start(&mut self, direction: [f32; 2]) {
        for (i, step) in [(0, HALF_TURN), (1, TURN)] {
            self.target[i] = if direction[i] > 0.0 {
                step
            } else if direction[i] < 0.0 {
                -step
            } else {
                0.0
            };
            self.angle[i] = crate::fpu::fadd(self.angle[i], self.adjust[i]);
            self.turned[i] = crate::fpu::fadd(self.turned[i], self.adjust[i]);
            self.adjust[i] = 0.0;
        }
    }

    /// One step. `grabbing` is a grab's anim playing, which keeps a new
    /// rotation from starting and the stick from adjusting. Returns whether
    /// a new rotation started (the trick counts it as a new piece).
    pub fn step(&mut self, c: &AirControls, grabbing: bool, dt: f32) -> bool {
        self.step_walled(c, grabbing, dt, &mut || false)
    }

    /// [`Rotation::step`] with the wall turn's check (`air_wall_turn`,
    /// `0x135BE0`, called at `0x133694` and `0x133BE4`): `wall` answers
    /// whether the rider turns round (`rider_wall_turn_check`, not while a
    /// grab's anim or the wall turn's own plays: the caller's part). The
    /// game asks among the phases, before the rates, the adjustment and the
    /// angles' step: idle (from the step's start), where a turn keeps a
    /// new rotation from starting that step, and settling with the targets
    /// not reached. So the flip turns on to its negated target in the same
    /// step, which takes back from the score (`+0x34`) what it turns.
    /// Whether it turned is [`Rotation::walled`].
    pub fn step_walled(&mut self, c: &AirControls, grabbing: bool, dt: f32, wall: &mut dyn FnMut() -> bool) -> bool {

        self.walled = false;
        self.before = self.phase;
        let mut input = [c.spin, c.flip];
        let mut stick = c.adjust;
        let mut started = false;
        if input != [0.0; 2] {
            self.stick_turns = false;
        }
        if self.stick_turns {
            if stick == [0.0; 2] && self.idle > SETTLE_AFTER {
                self.stick_turns = false;
            }
            for (d, v) in input.iter_mut().zip(stick) {
                if *d == 0.0 {
                    *d = v;
                }
            }
            stick = [0.0; 2];
        }
        if grabbing {
            stick = [0.0; 2];
        } else if self.phase == Phase::Idle && wall() {
            self.wall_turn();
            self.walled = true;
        } else if self.phase == Phase::Idle && input != [0.0; 2] {
            input = snap8(input, 0.0);
            self.start(input);
            self.piece = [0.0; 2];
            self.speed = [SPIN_SPEED, FLIP_SPEED];
            self.rate = self.speed;
            self.phase = Phase::Starting;
            started = true;
        }

        match self.phase {
            Phase::Starting => {
                if self.target == [0.0; 2] {
                    input = [0.0; 2];
                    if self.angle == [0.0; 2] {
                        self.phase = Phase::Idle;
                    }
                } else if !(crate::fpu::fsub(self.angle[0], self.target[0]).abs() < crate::fpu::fsub(HALF_TURN, STARTED) && crate::fpu::fsub(self.angle[1], self.target[1]).abs() < crate::fpu::fsub(TURN, STARTED)) {
                    // Let go before it really started: it turns back.
                    if input == [0.0; 2] {
                        self.target = [0.0; 2];
                    }
                } else {
                    self.phase = Phase::Turning;
                }
            }
            Phase::Turning if input == [0.0; 2] => {
                // Let go: on to the target, or, once let go a while, to the
                // nearest whole step ahead within 45°.
                // In the EE's arithmetic (`0x13386C`–`0x133948`).
                use crate::fpu::{fadd, fsub};
                self.idle = fadd(self.idle, dt);
                let mut nearest = self.target;
                for (i, step) in [(0, HALF_TURN), (1, TURN)] {
                    if step < fsub(nearest[i], self.angle[i]).abs() {
                        nearest[i] = if nearest[i] < 0.0 { fadd(nearest[i], step) } else { fsub(nearest[i], step) };
                    }
                }
                let within = if self.idle > SETTLE_AFTER {
                    self.target = nearest;
                    EIGHTH_TURN
                } else {
                    0.0
                };
                if fsub(nearest[0], self.angle[0]).abs() <= within && fsub(nearest[1], self.angle[1]).abs() <= within {
                    self.phase = Phase::Settling;
                }
            }
            Phase::Turning => {
                // Held: near the target, the rotation extends by another step;
                // a direction held on the other axis adds a rotation there.
                self.idle = 0.0;
                for (held, d) in self.held.iter_mut().zip(input) {
                    *held = if d == 0.0 { 0.0 } else { crate::fpu::add(*held, dt) };
                }
                // In the EE's arithmetic (`0x1339AC`–`0x133B54`).
                use crate::fpu::{fadd, fsub, mul};
                for (i, step, slowing) in [(0, HALF_TURN, SPIN_SLOWING), (1, TURN, FLIP_SLOWING)] {
                    let t = self.target[i];
                    let after = if t == 0.0 { ADD_AFTER } else { 0.0 };
                    if fsub(self.angle[i], t).abs() <= EIGHTH_TURN && self.held[i] > after {
                        self.target[i] = if t == 0.0 {
                            self.extended = true;
                            if input[i] < 0.0 { -step } else { step }
                        } else if t < 0.0 {
                            fsub(t, step)
                        } else {
                            fadd(t, step)
                        };
                        // Past a whole turn (`gp+0x1C34`, `+0x1C38`, set at
                        // run time; a target of the file's 2π isn't past it).
                        if self.target[i].abs() > TURN {
                            self.speed[i] = mul(self.speed[i], slowing).max(SLOWEST);
                        }
                    }
                }
                if grabbing {
                    self.extended = true;
                }
            }
            Phase::Settling => {
                input = [0.0; 2];
                if self.angle == self.target {
                    self.angle = [0.0; 2];
                    self.target = [0.0; 2];
                    self.extended = false;
                    self.phase = Phase::Idle;
                } else if !grabbing {
                    if wall() {
                        self.wall_turn();
                        self.walled = true;
                    }
                } else if self.angle[1] != self.target[1] && (self.angle[1] < 0.0 && stick[1] > 0.0 || self.angle[1] > 0.0 && stick[1] < 0.0) {
                    // The stick pushes the way the flip turns.
                    stick[1] = -stick[1];
                }
            }
            Phase::Idle => {}
        }
        self.input = input;

        // The rates: pressing against the rotation slows it; let go, it
        // finishes quicker, easing in over its last 45°. The rider's stat
        // speeds each of them up, and × 2 more while `Rider+0x2EC` runs.
        // In the EE's arithmetic and order (`0x133C68`–`0x133FE0`).
        use crate::fpu::{fadd, fdiv, fsub, mul};
        let slow = fdiv(1.0, fadd(mul(self.stats.spin(), 0.349_495_53), 1.0));
        let fast = fadd(mul(self.stats.spin(), 0.500_259_16), 1.0);
        for i in 0..2 {
            let (t, a) = (self.target[i], self.angle[i]);
            self.rate[i] = if t == a {
                0.0
            } else {
                let rate = if mul(input[i], t) < 0.0 {
                    self.speed[i].min(mul(slow, AGAINST))
                } else if input[i] == 0.0 {
                    let gap = fsub(a, t);
                    let mut rate = self.speed[i];
                    if input[1 - i] == 0.0 {
                        // 0.15915492 = 1/2π (`gp−0x7498`).
                        let x = mul(gap.abs(), 0.159_154_92);
                        rate = fadd(mul(x, FINISH_FAR), mul(fsub(1.0, x), FINISH_NEAR)).max(rate);
                    }
                    let y = fdiv(gap.abs(), EIGHTH_TURN);
                    if y <= 1.0 { mul(rate, fadd(mul(y, 0.8), 0.199_999_99)) } else { rate }
                } else {
                    self.speed[i]
                };
                mul(rate, fast)
            };
            if c.boosted {
                self.rate[i] = mul(self.rate[i], 1.999_750_3);
            }
        }
        self.boosted = c.boosted;

        // The stick's adjustment, then the rotation, each axis in turn. The
        // adjustment turns toward ±100° (or holds where it is), quickest far
        // from there, and carries the rotation with it.
        for v in &mut stick {
            if v.abs() < STICK_DEAD {
                *v = 0.0;
            }
        }
        // In the EE's arithmetic and order (`0x134010`–`0x1343D8`): each
        // axis's step toward its goal ((|stick| × 0.5 + 0.5) × (the
        // nearness × 0.049997117 for the spin, 0.050006095 for the flip),
        // not scaled by the time), the rotation carried with it, then on
        // toward its target by the rate × 0.016666668 (the rate itself
        // takes the time scale).
        const STEP: [f32; 2] = [0.049_997_117, 0.050_006_095];
        for (i, push) in stick.into_iter().enumerate() {
            let before = self.angle[i];
            // The flip's reach is 20° while the board is pressed (the
            // nearness below still measures by 100°).
            let reach = if i == 1 && c.press { PRESS_ADJUST } else { ADJUST };
            let goal = if push < 0.0 {
                -reach
            } else if push > 0.0 {
                reach
            } else {
                self.adjust[i]
            };
            let goal = if i == 1 && 0.0 < goal { goal.min(EIGHTH_TURN) } else { goal };
            let near = fdiv(mul(fsub(goal, self.adjust[i]).abs(), 10.0), ADJUST);
            let near = if 0.1 <= near { near.min(1.0) } else { 0.1 };
            let adjust = approach(self.adjust[i], goal, mul(fadd(mul(push.abs(), 0.5), 0.5), mul(near, STEP[i])));
            let carried = fsub(fadd(self.angle[i], adjust), self.adjust[i]);
            if self.angle[i] < self.target[i] {
                self.angle[i] = carried.min(self.target[i]);
            } else if self.target[i] < self.angle[i] {
                self.angle[i] = carried.max(self.target[i]);
            }
            self.adjust[i] = adjust;
            let a = self.angle[i];
            self.angle[i] = approach(a, self.target[i], mul(self.rate[i], 0.016_666_668));
            self.turned[i] = fadd(self.turned[i], fsub(self.angle[i], a));
            self.piece[i] = fadd(self.piece[i], fsub(self.angle[i], before));
        }
        // The tilt's shares aimed (`+0x290`–`+0x2A0`, `0x1343B8`–`0x1343D8`):
        // the adjustment × 1/100°, a sixth of the way a tick at most. They
        // move after the state step (`rider_smooth_values`,
        // [`Rotation::smooth_shares`]), so the tilt's pick at the step's end
        // (`0x13443C`, `0x134450`) reads them as the last tick left them.
        for i in 0..2 {
            self.shares[i].aim(mul(self.adjust[i], fdiv(1.0, ADJUST)), 0.166_666_67);
        }
        started
    }

    /// The larger of the adjustment's two shares, 0 to 1: how far the tilt
    /// anims lean.
    pub fn tilt(&self) -> f32 {
        self.shares[0].value.abs().max(self.shares[1].value.abs()).min(1.0)
    }

    /// The air state's choice of anim after its step (the end of
    /// `state_air_input`; not while a grab's anim plays): the new anim and
    /// its rate, if it changes. `current` is the air anim playing,
    /// `landing_in` the predicted time to the landing, `switch` the stance
    /// flag (`Rider+0x320`, [`crate::board::Board::stance`]), which mirrors
    /// the spin's side.
    ///
    /// None while the wall turn's anim (0x120) plays. With the stick's
    /// adjustment, the tilt toward it (0x129–0x130), unless a takeoff or
    /// spin start plays. Otherwise: a rotation just started,
    /// its start (0x10D–0x114 by the D-pad's direction, at (1 + 0.5·stat) ×
    /// the faster rate / 7); a rotation let go before it began, the idle
    /// (0x11F); turning on with a second axis or a grab, once the idle or a
    /// loop comes round, the turning loop toward what's left (0x125–0x128);
    /// settling, the start's finish (0x132–0x139), timed to end with the
    /// rotation (at most twice as fast); otherwise from the idle, the
    /// landing anim (0x131) once the landing is nearer than its length,
    /// timed to it, and back to the idle if the landing moves away.
    pub fn choose(&self, current: Option<&AirPlay>, landing_in: Option<f32>, switch: bool) -> Option<(u16, f32)> {
        self.choose_at(current, landing_in, switch, &mut 1.0)
    }

    /// [`Rotation::choose`] with the anim controller's rate (`+0x1C`,
    /// [`crate::board::Anims::rate`]), which the game's choice goes
    /// through: a spin start, a finish and the landing approach set it to
    /// their rate first; a new anim then starts at the controller's rate,
    /// which goes back to 1. The anim playing picked again plays on, and a
    /// rate set for it stays on the controller (only a spin start can be
    /// picked again: the finish and the landing go only to another anim).
    /// The tilt, the idle and the turning loops set none: they start at
    /// the controller's.
    pub fn choose_at(&self, current: Option<&AirPlay>, landing_in: Option<f32>, switch: bool, controller: &mut f32) -> Option<(u16, f32)> {
        let (id, set) = self.pick(current, landing_in, switch)?;
        if let Some(rate) = set {
            *controller = rate;
        }
        if current.map(|a| a.id) == Some(id) {
            return None;
        }
        Some((id, std::mem::replace(controller, 1.0)))
    }

    /// The anim the air state picks and the rate it sets the controller
    /// to, if any (the anim may be the one playing).
    fn pick(&self, current: Option<&AirPlay>, landing_in: Option<f32>, switch: bool) -> Option<(u16, Option<f32>)> {
        let now = current.map(|a| a.id);
        // Nothing while the wall turn's anim plays (`0x1343E0`).
        if now == Some(anim::WALL_TURN) {
            return None;
        }
        let toward = |spin: f32, flip: f32| crate::fpu::atan2(flip, if switch { -spin } else { spin }).to_degrees();
        let (id, rate) = if self.adjust != [0.0; 2] {
            if current.is_some_and(|a| a.category() == 9) {
                return None;
            }
            (octant(toward(self.shares[0].value, self.shares[1].value), [0x129, 0x12A, 0x12B, 0x12C, 0x130, 0x12F, 0x12E, 0x12D]), None)
        } else if self.before == Phase::Idle && matches!(self.phase, Phase::Starting | Phase::Turning) {
            let id = octant(toward(self.input[0], self.input[1]), [0x10E, 0x112, 0x110, 0x111, 0x114, 0x10F, 0x113, 0x10D]);
            (id, Some(spin_anim_rate(self.stats.spin(), self.rate)))
        } else if self.phase == Phase::Starting && self.target == [0.0; 2] {
            (anim::IDLE, None)
        } else if self.phase == Phase::Turning {
            let current = current?;
            if !self.extended || current.category() != 2 || self.angle == self.target || !(current.ended || current.id == anim::IDLE) {
                return None;
            }
            let sign = |i: usize| (self.target[i] - self.angle[i]).signum() * f32::from(u8::from(self.target[i] != self.angle[i]));
            let d = toward(sign(0), sign(1));
            let id = if d.abs() > 157.5 || d > 112.5 {
                0x126
            } else if d > 22.5 {
                0x125
            } else if d >= -67.5 {
                0x127
            } else {
                0x128
            };
            (id, None)
        } else if self.phase == Phase::Settling && self.before != Phase::Settling {
            let id = match now {
                Some(0x10D | 0x116 | 0x11B | 0x121) => 0x132,
                Some(0x10E | 0x117 | 0x11C | 0x122) => 0x133,
                Some(0x10F | 0x11D | 0x123) => 0x134,
                Some(0x110 | 0x118 | 0x119 | 0x11E | 0x124) => 0x135,
                Some(0x111 | 0x125) => 0x136,
                Some(0x112 | 0x126) => 0x137,
                Some(0x113 | 0x127) => 0x138,
                Some(0x114 | 0x128) => 0x139,
                _ => anim::IDLE,
            };
            if now == Some(id) {
                return None;
            }
            // Op by op (`0x134A6C`–`0x134B78`): x = |angle − target| ×
            // 0.15915492, the time |angle − target| ÷ max(x × far + (1 − x)
            // × near, speed); the longer, halved while the trick boost runs
            // (`+0x2EC`), × 1 ÷ (stat × 0.50025916 + 1).
            use crate::fpu::{fadd as add, fdiv as div, fsub as sub, mul};
            let time = |i: usize| {
                let left = sub(self.angle[i], self.target[i]).abs();
                let x = mul(left, 0.159_154_92);
                div(left, add(mul(x, FINISH_FAR), mul(sub(1.0, x), FINISH_NEAR)).max(self.speed[i]))
            };
            let (spin, flip) = (time(0), time(1));
            let mut t = if spin < flip { flip } else { spin };
            if self.boosted {
                t = mul(t, 0.500_062_47);
            }
            let t = mul(t, div(1.0, add(mul(self.stats.spin(), 0.500_259_16), 1.0)));
            let length = air_clip(id).map_or(0.0, |c| c.length());
            (id, Some(if 0.001 < t { div(length, t) } else { 2.0 }.min(2.0)))
        } else {
            let left = landing_in?;
            let length = air_clip(anim::LANDING).map_or(0.0, |c| c.length());
            if now == Some(anim::IDLE) && length >= left {
                (anim::LANDING, Some(if left > 0.001 { (length / left).min(2.0) } else { 1.0 }))
            } else if now == Some(anim::LANDING) && length < left {
                (anim::IDLE, None)
            } else {
                return None;
            }
        };
        Some((id, rate))
    }
}

/// The game anim ids of the air state's anims (records `0x446590`).
pub mod anim {
    /// The takeoff without a prewind (clip 96).
    pub const TAKEOFF: u16 = 0x10C;
    /// The air idle (update kind 12: clip 115 once, then 116 looping).
    pub const IDLE: u16 = 0x11F;
    /// About to land (clip 126).
    pub const LANDING: u16 = 0x131;
    /// The wall turn (clip 117, `air_wall_turn`).
    pub const WALL_TURN: u16 = 0x120;
    /// Out of a nose or tail press into the air (`press_ollie`, `press_air`;
    /// clips 332 and 341, then the idle).
    pub const PRESS_NOSE: u16 = 0x1B;
    pub const PRESS_TAIL: u16 = 0x23;
}

/// An air anim's clip and frame count, its update kind, category and
/// default blend (s); kinds 11 and 12 have a second clip.
struct AirClip {
    clip: usize,
    frames: u16,
    kind: u8,
    category: u8,
    blend: f32,
    second: (usize, u16),
}

impl AirClip {
    /// A clip's length: its frame count less one, over 30.
    /// Its length as a sub-clip's (`0x313978`: (frames − 1) × 0.033333335
    /// in the EE's arithmetic).
    fn length(&self) -> f32 {
        crate::fpu::mul(f32::from(self.frames - 1), crate::anim::FRAME_TIME)
    }
}

/// The air anims, resolved through the anim → clip tables in RAM: the
/// takeoffs and spin starts (category 9, played once), the idle and the
/// turning loops (category 2), the tilts (category 1, update kind 11: a pose
/// scrubbed by the tilt's size under a loop), the landing and the finishes
/// (category 11).
fn air_clip(id: u16) -> Option<AirClip> {
    let one = |clip, frames, kind, category, blend| AirClip { clip, frames, kind, category, blend, second: (0, 0) };
    let i = |base: u16| usize::from(id - base);
    Some(match id {
        0x10C => one(96, 19, 0, 9, 0.1),
        0x1B => one(332, 16, 0, 9, 0.23),
        0x23 => one(341, 19, 0, 9, 0.23),
        0x10D..=0x114 => one(97 + i(0x10D), [23, 19, 13, 18, 15, 15, 15, 15][i(0x10D)], 0, 9, 0.1),
        0x115..=0x11E => one(105 + i(0x115), [15, 16, 16, 15, 17, 15, 16, 16, 17, 17][i(0x115)], 0, 9, 0.1),
        0x11F => AirClip { clip: 115, frames: 91, kind: 12, category: 2, blend: 0.23, second: (116, 56) },
        0x120 => one(117, 10, 0, 2, 0.23),
        0x121..=0x124 => one(118 + i(0x121), [72, 72, 24, 18][i(0x121)], 2, 2, 0.23),
        0x125..=0x128 => one(122 + i(0x125), 20, 2, 2, 0.23),
        0x129..=0x130 => AirClip {
            clip: [135, 141, 138, 142, 136, 140, 137, 139][i(0x129)],
            frames: 21,
            kind: 11,
            category: 1,
            blend: 0.23,
            second: [(143, 31), (149, 31), (146, 26), (150, 31), (144, 31), (148, 31), (145, 26), (147, 31)][i(0x129)],
        },
        0x131 => one(126, 16, 1, 11, 0.23),
        0x132..=0x139 => one(127 + i(0x132), [18, 18, 20, 15, 16, 16, 16, 16][i(0x132)], 0, 11, 0.23),
        _ => return None,
    })
}

/// One of eight anims by a direction (degrees from the spin's positive
/// side toward the flip's): beyond ±157.5°, (112.5, 157.5], (67.5, 112.5],
/// (22.5, 67.5], below −112.5°, [−112.5, −67.5), [−67.5, −22.5), the rest.
fn octant(d: f32, ids: [u16; 8]) -> u16 {
    if d.abs() > 157.5 {
        ids[0]
    } else if d > 112.5 {
        ids[1]
    } else if d > 67.5 {
        ids[2]
    } else if d > 22.5 {
        ids[3]
    } else if d < -112.5 {
        ids[4]
    } else if d < -67.5 {
        ids[5]
    } else if d < -22.5 {
        ids[6]
    } else {
        ids[7]
    }
}

/// What follows an air anim when it plays out (the record's end
/// behaviour, `0x103918`): the takeoff and the finishes go straight to the
/// air idle (1); each spin start to its turning loop (2, the table at
/// `0x4565E0`): 0x10D–0x114 → 0x121–0x128.
fn follow_up(id: u16) -> Option<u16> {
    match id {
        0x10C | 0x115 | 0x11A | 0x120 | 0x132..=0x139 | 0x1B | 0x23 => Some(anim::IDLE),
        0x10D..=0x114 => Some(0x121 + (id - 0x10D)),
        // The rail's takeoffs (`anim_end_spin_loop`, `0x104A60`).
        0x116 | 0x11B => Some(0x121),
        0x117 | 0x11C => Some(0x122),
        0x11D => Some(0x123),
        0x118 | 0x119 | 0x11E => Some(0x124),
        _ => None,
    }
}

pub(crate) type AirSubclips = (usize, f32, Option<(usize, f32, f32)>);

/// An air anim playing on the rider's top layer.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AirPlay {
    pub id: u16,
    /// Seconds to crossfade in: the record's default blend.
    pub fade: f32,
    /// It follows another straight on (end behaviours 1–3, 7, 8:
    /// `anim_swap`, `0x312840`): it takes the old one's place, its weight
    /// and the rest of its fade, what else fades keeping the shorter of its
    /// time left and the new one's blend ([`crate::anim::Clips::swap`]).
    pub swapped: bool,
    /// Seconds into its clip (the idle's: into the clip it's on).
    pub time: f32,
    pub rate: f32,
    /// At its end this step, or come round if it loops (`+0xC0`).
    pub ended: bool,
    /// The tilt's looping clip's time; whether the idle is on its loop.
    second: f32,
    looping: bool,
    /// Started and not yet stepped ([`AirPlay::fresh`]).
    fresh: bool,
}

impl AirPlay {
    pub(crate) fn known_key(key: u32) -> bool {
        u16::try_from(key).ok().and_then(air_clip).is_some()
    }

    /// Fading instances keep their update kind, but their end marker has
    /// been removed (0x311C28), so no end-behaviour follow-up starts here.
    pub(crate) fn advance_fading(key: u32, clip: usize, time: f32, second: Option<(usize, f32, f32)>, dt: f32, tilt: f32) -> Option<AirSubclips> {
        let id = u16::try_from(key).ok()?;
        air_clip(id)?;
        let mut play = Self::new(id, 1.0);
        play.adopt_subclips(clip, time, second);
        play.step(dt);
        Some(play.clips(tilt))
    }

    /// `anim_start_clip` (0x311C28): kinds outside 0–2 may revive the
    /// same animation even after its first subclip key has changed.
    pub(crate) fn revival_ignores_clip(key: u32) -> bool {
        u16::try_from(key).ok().and_then(air_clip).is_some_and(|c| c.kind > 2)
    }

    /// The live subclips copied from a fading instance by `anim_start_clip`.
    /// The controller, rather than a new air-state timer, owns their time.
    pub(crate) fn adopt_subclips(&mut self, clip: usize, time: f32, second: Option<(usize, f32, f32)>) {
        let Some(c) = air_clip(self.id) else { return };
        self.time = time;
        if c.kind == 12 {
            self.looping = clip == c.second.0;
        } else if c.kind == 11 {
            self.second = second.map_or(0.0, |s| s.1);
        }
        self.ended = false;
    }

    pub fn new(id: u16, rate: f32) -> Self {
        AirPlay { id, fade: air_clip(id).map_or(0.23, |c| c.blend), swapped: false, time: 0.0, rate, ended: false, second: 0.0, looping: false, fresh: true }
    }

    /// Started and not yet stepped: the anim update steps an anim on the
    /// tick a state starts it (`Tricks::step` does so for those started
    /// outside the air state's step).
    pub fn fresh(&self) -> bool {
        self.fresh
    }

    pub fn category(&self) -> u8 {
        air_clip(self.id).map_or(0, |c| c.category)
    }

    /// The anim record's default blend (s).
    pub fn blend(&self) -> f32 {
        self.fade
    }

    /// Plays on by `dt` at its rate (`rider_anim_update_kind`): kinds 0 and 1
    /// once, held at the end, where its end behaviour may put another in
    /// its place ([`follow_up`], at the controller's rate `controller`, as
    /// `anim_swap` starts it); 2 looping; 12 its first clip once, then
    /// its second looping; 11 its second clip looping (the first is scrubbed
    /// by the tilt, [`AirPlay::clips`]).
    pub fn advance(&mut self, dt: f32, controller: f32) {
        self.fresh = false;
        let was_ended = self.ended && matches!(air_clip(self.id).map(|c| c.kind), Some(0 | 1));
        self.step(dt);
        if self.ended && !was_ended
            && let Some(next) = follow_up(self.id)
        {
            *self = AirPlay { swapped: true, fresh: false, ..AirPlay::new(next, controller) };
        }
    }

    fn step(&mut self, dt: f32) {
        let Some(c) = air_clip(self.id) else { return };
        // Summed as the EE sums it (`anim_track_advance`).
        let step = crate::fpu::mul(self.rate, dt);
        let add = crate::fpu::fadd;
        let advance = crate::anim::track_advance;
        // The second clip's last frame's time: kinds 11 and 12 have one (a
        // single clip's `second` is (0, 0), whose 0 − 1 is never read).
        let second = || crate::fpu::mul(f32::from(c.second.1 - 1), crate::anim::FRAME_TIME);
        self.ended = false;
        match c.kind {
            2 => {
                self.ended = add(self.time, step) >= c.length();
                self.time = advance(self.time, step, c.length(), true);
            }
            11 => self.second = advance(self.second, step, second(), true),
            12 if self.looping => self.time = advance(self.time, step, second(), true),
            12 => {
                self.time = add(self.time, step);
                if self.time >= c.length() {
                    (self.time, self.looping) = (0.0, true);
                }
            }
            _ => {
                self.time = add(self.time, step).clamp(0.0, c.length());
                self.ended = self.time >= c.length();
            }
        }
    }

    /// What to draw: a clip at a time, and for a tilt (update kind 11,
    /// `0x1043F8`) its pose clip at `tilt` × its length weighing 0.75 × (1 −
    /// `tilt`), under its loop weighing the rest.
    pub fn clips(&self, tilt: f32) -> (usize, f32, Option<(usize, f32, f32)>) {
        let Some(c) = air_clip(self.id) else { return (0, 0.0, None) };
        match c.kind {
            // In the EE's arithmetic: t × l₀, t × 0.75 + 0.25.
            11 => (c.clip, crate::fpu::mul(tilt, c.length()), Some((c.second.0, self.second, crate::fpu::fadd(crate::fpu::mul(tilt, 0.75), 0.25)))),
            12 if self.looping => (c.second.0, self.time, None),
            _ => (c.clip, self.time, None),
        }
    }
}

/// The prewind's direction among nine (`0x12EE30`): none, then by the angle
/// from the spin's positive side toward the flip's negative one, the
/// spin's side mirrored when riding switch.
fn prewind_group(prewind: [f32; 2], switch: bool) -> usize {
    if prewind == [0.0; 2] {
        return 0;
    }
    let d = crate::fpu::atan2(-prewind[1], if switch { -prewind[0] } else { prewind[0] }).to_degrees();
    1 + usize::from(octant(d, [0, 1, 2, 3, 4, 5, 6, 7]))
}

/// Off a rail in the air, the grind stance's anim (`rail_off_stance`,
/// `0x115640`): 0x11A for stance 3, 0x115 for 4, else 0x10C; none with no
/// grind stance.
pub fn rail_off_anim(stance: u8) -> Option<u16> {
    match stance {
        0 => None,
        3 => Some(0x11A),
        4 => Some(0x115),
        _ => Some(anim::TAKEOFF),
    }
}

/// The takeoff anim by the prewind (`0x12EE30` with the table at
/// `0x43D440`), its column the grind stance (`Rider+0x328`: 0 off a rail,
/// 1 and 2 a 50/50, 3 and 4 across): 0x10C with none, else the spin start
/// of its direction; across a rail 0x11A or 0x115 with none, else the
/// rail's own starts (0x116–0x11E). With a prewind the air state's entry
/// plays it at (1 + 0.5·stat) × the faster rate / 7.
pub fn takeoff_anim(prewind: [f32; 2], switch: bool, grind: u8) -> u16 {
    const TAKEOFFS: [[u16; 5]; 9] = [
        [0x10C, 0x10C, 0x10C, 0x11A, 0x115],
        [0x10E, 0x10E, 0x10E, 0x11C, 0x117],
        [0x114, 0x114, 0x114, 0x11C, 0x117],
        [0x10F, 0x10F, 0x10F, 0x11D, 0x119],
        [0x113, 0x113, 0x113, 0x11B, 0x116],
        [0x112, 0x112, 0x112, 0x11C, 0x117],
        [0x110, 0x110, 0x110, 0x11E, 0x118],
        [0x111, 0x111, 0x111, 0x11B, 0x116],
        [0x10D, 0x10D, 0x10D, 0x11B, 0x116],
    ];
    TAKEOFFS[prewind_group(prewind, switch)][usize::from(grind.min(4))]
}

/// The crouch's clip by the prewind (`0x12EE30` with `0x43D388`): with
/// none, anim 0xF5 (clip 73, looping); else one of eight by its direction
/// (anims 0xF6–0xFD), at the prewind's size × its length (update kind 7,
/// `0x104358`): the clip and that time.
pub fn crouch_clip(prewind: [f32; 2], switch: bool, grind: u8) -> (usize, Option<f32>) {
    // The table at `0x43D388`, its column the grind stance as the
    // takeoff's: anims 0xF5–0x10B are clips 73–95; with no prewind they
    // loop (0xF5, on a rail across 0x107 and 0x102).
    const CROUCHES: [[u16; 5]; 9] = [
        [0xF5, 0xF5, 0xF5, 0x107, 0x102],
        [0xF7, 0xFF, 0xFF, 0x109, 0x104],
        [0xFD, 0xFD, 0xFD, 0x109, 0x104],
        [0xF8, 0x100, 0x100, 0x10A, 0x106],
        [0xFC, 0xFC, 0xFC, 0x108, 0x103],
        [0xFB, 0xFB, 0xFB, 0x109, 0x104],
        [0xF9, 0x101, 0x101, 0x10B, 0x105],
        [0xFA, 0xFA, 0xFA, 0x108, 0x103],
        [0xF6, 0xFE, 0xFE, 0x108, 0x103],
    ];
    let group = prewind_group(prewind, switch);
    let k = usize::from(CROUCHES[group][usize::from(grind.min(4))] - 0xF5);
    (73 + k, (group > 0).then(|| prewind_time(73 + k, prewind)))
}

/// The anim rate of a spin's start or takeoff (`state_air_enter`,
/// `0x13329C`; `state_air_input`, `0x13470C`): (stat × 0.50025916 + 1) ×
/// the faster of the rotation's rates (`+0x2DC`, `+0x2E0`) × 0.1428493, by
/// `mul.s`/`add.s` in that order.
pub fn spin_anim_rate(stat: f32, rate: [f32; 2]) -> f32 {
    use crate::fpu::{fadd, mul};
    mul(mul(fadd(mul(stat, 0.500_259_16), 1.0), rate[1].max(rate[0])), 0.142_849_3)
}

/// A crouch's prewind pose's time (`anim_kind_prewind`, `0x104358`, update
/// kind 7): the prewind's size × the clip's length (its sub-clip's `+0x10`,
/// the frames less one × 1/30, as `anim::clip_length`); clips 73–95.
pub fn prewind_time(clip: usize, prewind: [f32; 2]) -> f32 {
    const FRAMES: [u16; 23] = [41, 11, 10, 11, 12, 11, 11, 12, 11, 10, 10, 10, 11, 31, 9, 9, 9, 9, 30, 10, 10, 10, 10];
    let length = crate::fpu::mul(f32::from(FRAMES[clip - 73] - 1), crate::anim::FRAME_TIME);
    crate::fpu::mul(prewind_size(prewind), length)
}

/// The prewind's size: the larger of its two values' sizes (`0x104378`).
pub fn prewind_size(prewind: [f32; 2]) -> f32 {
    let (a, b) = (prewind[1].abs(), prewind[0].abs());
    if a < b { b } else { a }
}

/// The prewind (`Rider+0x2A4`, `+0x2B0`): while crouching, the D-pad's
/// spin and flip each aim at −1, 0 or 1 and close a twelfth of the gap per
/// 60 Hz step (`state_crouch_input`).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prewind {
    pub value: [f32; 2],
    /// Targets +0x2AC/+0x2B8 and per-tick rates +0x2A8/+0x2B4,
    /// retained when the state sets no new aims (`0x1211F8`).
    pub target: [f32; 2],
    pub rate: [f32; 2],
    /// Moved this tick by the crouch ([`Prewind::coast`]); on any other
    /// tick [`Prewind::tick_end`] moves it.
    pub stepped: bool,
}

impl Prewind {
    /// The tick's end: `rider_smooth_values` (`0x1211F8`) moves the prewind
    /// toward its aims in every state, so one the crouch didn't move this
    /// tick (the jump's tick, the air, a crash) goes on toward the aims the
    /// crouch left.
    pub fn tick_end(&mut self) {
        if !std::mem::take(&mut self.stepped) {
            self.coast();
            self.stepped = false;
        }
    }

    pub fn crouch(&mut self, spin: f32, flip: f32, on_rail: bool) {
        // 5.00009 × the gap a second on a rail, 5.000027 off it.
        let pace = if on_rail { 5.00009 } else { 5.000027 };
        for (i, d) in [spin, flip].into_iter().enumerate() {
            let target = if d < -0.2 {
                -1.0
            } else if d > 0.2 {
                1.0
            } else {
                0.0
            };
            self.target[i] = target;
            // `0x12ED94`–`0x12EDCC`: (pace × |gap|) × 0.016666668.
            self.rate[i] = crate::fpu::mul(crate::fpu::mul(pace, crate::fpu::fsub(target, self.value[i]).abs()), 0.016_666_668);
        }
        self.coast();
    }

    /// While a landing (category 10) or the turn round (0x15) plays, the
    /// crouch lets the prewind go: toward 0 by 0.0833 a step.
    pub fn settle(&mut self) {
        self.target = [0.0; 2];
        self.rate = [0.083_333_79; 2];
        self.coast();
    }

    /// The state returned without setting aims: the common smoothing
    /// still runs once, using each axis's retained target and rate.
    pub fn coast(&mut self) {
        for i in 0..2 {
            self.value[i] = approach(self.value[i], self.target[i], self.rate[i]);
        }
        self.stepped = true;
    }

    /// At the jump: within 0.2 nothing, else snapped to the eight directions
    /// in place (`0x1158B8` on `+0x2A4`/`+0x2B0`, `state_crouch_input`), the
    /// aims and rates kept; `state_air_enter` reads it, and it goes on
    /// through the air (the crouch's anim fading out under the takeoff
    /// reads it) until the air state's exit clears it (`state_air_exit`,
    /// `0x134CB0`: [`Prewind::default`]).
    pub fn release(&mut self) -> [f32; 2] {
        self.value = snap8(self.value, 0.2);
        self.value
    }
}

/// `0x1158B8`: each of (spin, flip) within `dead` of zero is zero; the pair
/// then points at the nearest of eight directions, keeping its length, each
/// held within ±1.
fn snap8(v: [f32; 2], dead: f32) -> [f32; 2] {
    // In the EE's arithmetic (`0x1158B8`): the length by `sqrt.s`, the
    // angle by the inline atan2 round `math_atan`, the eighth n = (int)(the
    // angle / 0.78539824 ± 0.5), n × 0.78539824 through `math_sincos`, each
    // × the length held within ±1, under 0.001 0.
    use crate::fpu::{fadd, fdiv, fsqrt, mul};
    let v = v.map(|x| if x.abs() <= dead { 0.0 } else { x });
    let len = fsqrt(fadd(mul(v[0], v[0]), mul(v[1], v[1])));
    if len == 0.0 {
        return v;
    }
    const STEP: f32 = 0.785_398_24;
    let angle = crate::fpu::atan2(v[1], v[0]);
    let q = fdiv(angle, STEP);
    let n = (if angle < 0.0 { fadd(q, -0.5) } else { fadd(q, 0.5) }) as i32;
    let (s, c) = crate::fpu::sincos(mul(n as f32, STEP));
    let held = |x: f32| {
        let x = mul(x, len);
        let x = if -1.0 <= x { x.min(1.0) } else { -1.0 };
        if x.abs() < 0.001 { 0.0 } else { x }
    };
    [held(c), held(s)]
}

#[cfg(test)]
mod tests {
    #[test]
    fn fading_air_updates_subclip_times_without_end_followups() {
        let dt = crate::board::DT;
        let idle = AirPlay::advance_fading(u32::from(anim::IDLE), 115, 3.0, None, dt, 0.0).unwrap();
        assert_eq!(idle, (116, 0.0, None));
        let idle_loop = AirPlay::advance_fading(u32::from(anim::IDLE), 116, 0.5, None, dt, 0.0).unwrap();
        assert_eq!(idle_loop, (116, crate::fpu::add(0.5, dt), None));
        let tilt = AirPlay::advance_fading(0x129, 135, 0.0, Some((143, 0.5, 0.25)), dt, 1.0).unwrap();
        assert_eq!(tilt.0, 135);
        assert_eq!(tilt.2, Some((143, crate::fpu::add(0.5, dt), 1.0)));
        let once = AirPlay::advance_fading(u32::from(anim::TAKEOFF), 96, 1.0, None, dt, 0.0).unwrap();
        assert_eq!(once, (96, 18.0 / 30.0, None));
        assert!(AirPlay::advance_fading(0x4_0000 | 157, 157, 0.0, None, dt, 0.0).is_none());
    }

    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Steps with `c` until `done` or `limit` seconds, returning the time taken.
    fn run(r: &mut Rotation, c: AirControls, limit: f32, done: impl Fn(&Rotation) -> bool) -> f32 {
        let mut t = 0.0;
        while t < limit && !done(r) {
            r.step(&c, false, DT);
            t += DT;
        }
        t
    }

    #[test]
    fn a_tap_turns_back_and_a_press_finishes_a_half_turn() {
        let right = AirControls { spin: 1.0, ..AirControls::default() };
        // Let go within the first 5°: back to the start.
        let mut r = Rotation::takeoff([0.0; 2]);
        r.step(&right, false, DT);
        run(&mut r, AirControls::default(), 2.0, |r| r.phase == Phase::Idle);
        assert_eq!(r.drawn()[0], 0.0);
        // Held a little longer: it finishes the 180.
        let mut r = Rotation::takeoff([0.0; 2]);
        run(&mut r, right, 0.2, |_| false);
        run(&mut r, AirControls::default(), 2.0, |r| r.phase == Phase::Idle);
        assert!((r.drawn()[0] - PI).abs() < 1e-4, "{:?}", r.drawn());
    }

    #[test]
    fn holding_on_extends_the_spin_and_a_long_one_slows() {
        let right = AirControls { spin: 1.0, ..AirControls::default() };
        let mut r = Rotation::takeoff([0.0; 2]);
        // At 4.5 rad/s × the stat, a 360 takes about 1.3 s.
        let t = run(&mut r, right, 3.0, |r| r.turned[0] >= TAU);
        assert!((1.25..1.45).contains(&t), "{t} s");
        let t = run(&mut r, right, 3.0, |r| r.turned[0] >= TAU + PI);
        assert!(t > PI / (SPIN_SPEED * 1.05), "the third half turn took {t} s");
        run(&mut r, AirControls::default(), 3.0, |r| r.phase == Phase::Idle);
        let half_turns = r.drawn()[0] / PI;
        assert!((half_turns - half_turns.round()).abs() < 1e-3 && half_turns >= 3.0, "{half_turns}");
    }

    #[test]
    fn a_full_prewind_starts_a_fast_flip_at_takeoff() {
        let mut p = Prewind::default();
        for _ in 0..60 {
            p.crouch(0.0, -1.0, false);
        }
        let mut r = Rotation::takeoff(p.release());
        // Snapped in place and kept until the air state's exit.
        assert!(p.value[0] == 0.0 && p.value[1] < -0.99 && p.target == [0.0, -1.0], "{p:?}");
        assert!(r.rate[1] > 4.6 && r.phase == Phase::Starting, "{:?}", r.rate);
        // Let go at once, it turns back; held through the takeoff (or the
        // stick held its way), it goes on.
        let mut back = r.clone();
        back.step(&AirControls::default(), false, DT);
        assert_eq!(back.target, [0.0; 2]);
        for _ in 0..3 {
            r.step(&AirControls { adjust: [0.0, -1.0], ..AirControls::default() }, false, DT);
        }
        let t = run(&mut r, AirControls::default(), 3.0, |r| r.phase == Phase::Idle);
        assert!((r.drawn()[1] + TAU).abs() < 1e-4 && t < 1.4, "{:?} after {t} s", r.drawn());
    }

    #[test]
    fn the_stick_adjusts_up_to_100_degrees_and_carries_the_spin() {
        let mut r = Rotation::takeoff([0.0; 2]);
        run(&mut r, AirControls { adjust: [1.0, 0.0], ..AirControls::default() }, 2.0, |_| false);
        assert!((r.adjust[0] - ADJUST).abs() < 1e-4, "{:?}", r.adjust);
        // A spin started from there counts the adjustment toward its half turn.
        r.step(&AirControls { spin: 1.0, ..AirControls::default() }, false, DT);
        run(&mut r, AirControls::default(), 2.0, |r| r.phase == Phase::Idle);
        assert!((r.drawn()[0] - PI).abs() < 1e-4, "{:?}", r.drawn());
        // Forward, a flip adjusts to 45° only.
        run(&mut r, AirControls { adjust: [0.0, 1.0], ..AirControls::default() }, 2.0, |_| false);
        assert!((r.adjust[1] - std::f32::consts::FRAC_PI_4).abs() < 1e-4, "{:?}", r.adjust);
    }

    #[test]
    fn the_press_held_in_the_air_picks_its_end_and_holds_the_flip_to_20_degrees() {
        // The pad's field: beyond ±0.5.
        assert_eq!([press_field(0.5), press_field(0.51), press_field(-0.6), press_field(-0.5)], [0, 1, -1, 0]);
        // The end: the tail with the flip adjusted back, or level with the
        // stick down; otherwise the nose.
        assert_eq!([press_side(0, -0.3), press_side(1, -0.1), press_side(1, 0.0), press_side(-1, 0.0), press_side(-1, 0.2)], [0, 2, 1, 2, 1]);
        // Pressing, the stick takes the flip's adjustment to 20° either way,
        // the spin's still to 100°.
        let mut r = Rotation::takeoff([0.0; 2]);
        run(&mut r, AirControls { adjust: [1.0, -1.0], press: true, ..AirControls::default() }, 2.0, |_| false);
        assert!((r.adjust[1] + PRESS_ADJUST).abs() < 1e-4 && (r.adjust[0] - ADJUST).abs() < 1e-4, "{:?}", r.adjust);
        // Let go, it holds there; adjusted further first, pressing holds it too.
        run(&mut r, AirControls { adjust: [0.0, -1.0], ..AirControls::default() }, 2.0, |_| false);
        run(&mut r, AirControls { press: true, ..AirControls::default() }, 0.5, |_| false);
        assert!((r.adjust[1] + ADJUST).abs() < 1e-4, "{:?}", r.adjust);
    }

    #[test]
    fn a_spin_plays_its_start_then_its_finish() {
        let right = AirControls { spin: 1.0, ..AirControls::default() };
        let mut r = Rotation::takeoff([0.0; 2]);
        let mut play = AirPlay::new(anim::TAKEOFF, 1.0);
        r.step(&right, false, DT);
        let (id, rate) = r.choose(Some(&play), None, false).unwrap();
        // A spin to the right starts with anim 0x10D (mirrored riding switch),
        // at (1 + 0.5·stat) × 4.5 rad/s × the stat / 7.
        assert_eq!(id, 0x10D);
        assert!((rate - 0.71).abs() < 0.02, "{rate}");
        assert_eq!(r.choose(Some(&play), None, true).map(|c| c.0), Some(0x10E));
        play = AirPlay::new(id, rate);
        // Let go: settling, the finish, timed to the rest of the turn.
        run(&mut r, right, 0.2, |_| false);
        let mut finish = None;
        for _ in 0..120 {
            r.step(&AirControls::default(), false, DT);
            if let Some(c) = r.choose(Some(&play), None, false) {
                finish = Some(c);
                break;
            }
        }
        let (id, rate) = finish.unwrap();
        assert_eq!(id, 0x132);
        assert!(rate > 0.5 && rate <= 2.0, "{rate}");
    }

    /// The controller's rate (`+0x1C`): a spin start sets it, starts at it
    /// and puts it back to 1; the start picked again while it plays leaves
    /// it set, and the next anim picked without a rate of its own (the
    /// tilt) starts at it, then puts it back.
    #[test]
    fn a_spin_start_picked_again_leaves_the_controllers_rate() {
        let right = AirControls { spin: 1.0, ..AirControls::default() };
        let mut r = Rotation::takeoff([0.0; 2]);
        r.step(&right, false, DT);
        let mut controller = 1.0;
        let (id, rate) = r.choose_at(Some(&AirPlay::new(anim::TAKEOFF, 1.0)), None, false, &mut controller).unwrap();
        assert_eq!((id, controller), (0x10D, 1.0));
        assert!((rate - 0.71).abs() < 0.02, "{rate}");
        assert_eq!(r.choose_at(Some(&AirPlay::new(id, rate)), None, false, &mut controller), None);
        assert_eq!(controller, rate);
        let mut tilting = Rotation::takeoff([0.0; 2]);
        tilting.step(&AirControls { adjust: [1.0, 0.0], ..AirControls::default() }, false, DT);
        assert_eq!(tilting.choose_at(Some(&AirPlay::new(anim::IDLE, 1.0)), None, false, &mut controller), Some((0x12D, rate)));
        assert_eq!(controller, 1.0);
    }

    #[test]
    fn the_tilt_is_picked_from_the_shares_as_the_last_tick_left_them() {
        // The air state's step aims the shares; `rider_smooth_values` moves
        // them after it, so the pick at the step's end reads last tick's.
        let mut r = Rotation::takeoff([0.0; 2]);
        let idle = AirPlay::new(anim::IDLE, 1.0);
        let back = AirControls { adjust: [0.0, -1.0], ..AirControls::default() };
        for _ in 0..10 {
            r.step(&back, false, DT);
            r.smooth_shares();
        }
        assert_eq!(r.choose(Some(&idle), None, false).map(|c| c.0), Some(0x12F));
        let forward = AirControls { adjust: [0.0, 1.0], ..AirControls::default() };
        r.step(&forward, false, DT);
        assert!(r.shares[1].value < 0.0);
        assert_eq!(r.choose(Some(&idle), None, false).map(|c| c.0), Some(0x12F));
        for _ in 0..20 {
            r.smooth_shares();
            r.step(&forward, false, DT);
        }
        assert_eq!(r.choose(Some(&idle), None, false).map(|c| c.0), Some(0x12B));
        // The air's exit aims them at 0, a sixtieth a tick.
        let before = r.shares[1].value;
        r.exit_shares();
        r.smooth_shares();
        assert_eq!(r.shares[1].value, crate::fpu::fsub(before, 0.016_666_668));
    }

    #[test]
    fn the_stick_tilts_and_the_idle_turns_to_the_landing() {
        let mut r = Rotation::takeoff([0.0; 2]);
        let takeoff = AirPlay::new(anim::TAKEOFF, 1.0);
        r.step(&AirControls { adjust: [1.0, 0.0], ..AirControls::default() }, false, DT);
        // Not over the takeoff (category 9); over anything else, the tilt its way.
        assert_eq!(r.choose(Some(&takeoff), None, false), None);
        assert_eq!(r.choose(Some(&AirPlay::new(anim::IDLE, 1.0)), None, false), Some((0x12D, 1.0)));
        let calm = Rotation::takeoff([0.0; 2]);
        let idle = AirPlay::new(anim::IDLE, 1.0);
        assert_eq!(calm.choose(Some(&idle), Some(1.0), false), None);
        let (id, rate) = calm.choose(Some(&idle), Some(0.25), false).unwrap();
        assert_eq!(id, anim::LANDING);
        assert!((rate - 2.0).abs() < 1e-6, "0.5 s of clip in 0.25 s, at most twice as fast: {rate}");
    }

    #[test]
    fn played_out_the_takeoff_and_spin_starts_follow_on() {
        let mut takeoff = AirPlay::new(anim::TAKEOFF, 1.0);
        for _ in 0..40 {
            takeoff.advance(DT, 1.0);
        }
        assert!(takeoff.id == anim::IDLE && takeoff.swapped);
        let mut start = AirPlay::new(0x10D, 1.0);
        for _ in 0..50 {
            start.advance(DT, 1.0);
        }
        assert_eq!(start.id, 0x121);
        // The loop it goes on to starts at the controller's rate then
        // (`anim_swap`), whatever the start played at.
        let mut start = AirPlay::new(0x10D, 1.0);
        for _ in 0..50 {
            start.advance(DT, 1.3);
        }
        assert_eq!((start.id, start.rate), (0x121, 1.3));
    }

    #[test]
    fn the_prewind_picks_the_crouch_and_takeoff() {
        assert_eq!(takeoff_anim([0.0; 2], false, 0), anim::TAKEOFF);
        assert_eq!(takeoff_anim([1.0, 0.0], false, 0), 0x10D);
        // Down, a back flip: the same start as one begun in the air.
        assert_eq!(takeoff_anim([0.0, -1.0], false, 0), 0x10F);
        // Across a rail, the rail's own.
        assert_eq!(takeoff_anim([0.0; 2], false, 3), 0x11A);
        assert_eq!(takeoff_anim([1.0, 0.0], false, 4), 0x116);
        assert_eq!(crouch_clip([0.0; 2], false, 0), (73, None));
        assert_eq!(crouch_clip([0.0; 2], false, 4), (86, None));
        let (clip, at) = crouch_clip([0.5, 0.0], false, 0);
        assert_eq!(clip, 74);
        assert!((at.unwrap() - 0.5 * 10.0 / 30.0).abs() < 1e-6);
        // On a 50/50, a straight prewind has its own (0xFE, clip 82).
        assert_eq!(crouch_clip([0.5, 0.0], false, 1).0, 82);
    }

    #[test]
    fn snapping_keeps_eight_directions() {
        assert_eq!(snap8([0.1, 0.9], 0.2), [0.0, 0.9]);
        let d = snap8([0.7, 0.6], 0.0);
        assert!((d[0] - d[1]).abs() < 1e-6 && d[0] < 1.0, "{d:?}");
    }
}
