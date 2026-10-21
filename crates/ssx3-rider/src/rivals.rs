//! Riders against riders (`docs/code/rivals.md`): bumps between riders,
//! punches and blocks with the shoulder buttons on the snow, the knocks they
//! give and the wobble or crash that follows.

use crate::rand::Rand;
use std::f32::consts::PI;

use glam::Vec3;

use crate::board::Board;
use crate::crash::{self, Axes};
use crate::lean::approach;

/// The characters' weights (`character_weight`, `0x5303B0` + character ×
/// 0x88): Moby, Kaori, Allegra, Mac, Zoe, Griff, Elise, Nate, Psymon, Viggo.
pub const WEIGHTS: [f32; 10] = [75.0, 60.0, 60.0, 65.0, 65.0, 85.0, 70.0, 84.0, 75.0, 75.0];

/// A rider's mass (`rider_mass`, `0x11FF98`): its weight × (1 + 1.5 × its
/// toughness, `0x148F50`) × (10 × boost + 1).
pub fn mass(b: &Board) -> f32 {
    // In the EE's arithmetic (`0x11FFEC`–`0x12002C`): (weight ×
    // (toughness × 1.5003352 + 1)) × (boost × 10 + 1).
    use crate::fpu::{fadd, mul};
    let weight = WEIGHTS[b.character.min(9)];
    mul(mul(weight, fadd(mul(b.stats.toughness(), 1.500_335_2), 1.0)), fadd(mul(b.boosts.boost, 10.0), 1.0))
}

/// Each character's friend and rival in a new career: `0x4402F8`, 12 bytes
/// per character, of which `charsave_reset_relations` (`0x151A50`, the only
/// reader) takes the words at `+4` (the friend) and `+8` (the rival) by
/// the record's character (`+0xBC0`, which `charsave_bolts_init` sets
/// first). The first words (1, 2, 3, 0, 4, …) are read by nothing; the
/// table looks one record out of step with them, which makes Mac his own
/// rival, but that's the game's data.
pub const FRIEND_RIVAL: [(usize, usize); 10] = [(3, 8), (3, 6), (1, 0), (4, 3), (0, 9), (7, 3), (7, 2), (5, 9), (4, 1), (0, 5)];

/// One character's rivalry record about another (`+0xBC1` + other × 3 of
/// its save record): the relation (0 friend, 1 neutral, 2, 3 rival), the
/// aggression level and the points (`docs/code/backend.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rivalry {
    pub relation: i8,
    pub level: i8,
    pub points: i8,
}

/// The characters' rivalries in the three save banks (`0x4A66A8`, 0x9B50
/// bytes each: profile 0, profile 1, and bank 2, the AI riders'), each ten
/// characters' records about the ten (`ai_aggression`'s table).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Relations {
    pub banks: [[[Rivalry; 10]; 10]; 3],
}

impl Default for Relations {
    /// A new career in every bank (`charsave_reset_relations`): every
    /// record the 3 bytes at `0x4A0B98` (1, 0, 0: neutral), then the
    /// character's friend's relation and level (0, 0) and its rival's (3,
    /// 2), the points left at 0 (the friend checked first).
    fn default() -> Self {
        let neutral = Rivalry { relation: 1, level: 0, points: 0 };
        let mut bank = [[neutral; 10]; 10];
        for (c, &(friend, rival)) in FRIEND_RIVAL.iter().enumerate() {
            bank[c][rival] = Rivalry { relation: 3, level: 2, points: 0 };
            bank[c][friend] = Rivalry { relation: 0, level: 0, points: 0 };
        }
        Relations { banks: [bank; 3] }
    }
}

impl Relations {
    /// `ai_aggression` (`0x155BC0`) of rider `a` against rider `b`, each its
    /// bank (`rider_profile`: a player's profile, the AI's bank 2) and
    /// character: 3 when `a` is the event's rival, else `b`'s record about
    /// `a`'s character, its level.
    pub fn aggression(&self, a: (usize, usize), b: (usize, usize), rival: Option<usize>) -> i8 {
        if rival == Some(a.1) { 3 } else { self.banks[b.0][b.1][a.1].level }
    }

    /// The relation of rider `b` toward rider `a` (`0x155B20`, as
    /// [`Relations::aggression`] reads its level): 2 when `a` is the event's
    /// rival.
    pub fn relation(&self, a: (usize, usize), b: (usize, usize), rival: Option<usize>) -> i8 {
        if rival == Some(a.1) { 2 } else { self.banks[b.0][b.1][a.1].relation }
    }

    /// `aggression_tally` (`0x155C60`, `rider_knock`'s rivalry events): the
    /// hitter's record about the knocked rider gains 1, 2, 4 or 6 points by
    /// `kind` (a bump that wobbles, one that crashes, a punch that wobbles,
    /// one that crashes); its level is the points ÷ 5, and when that rises
    /// the relation caps it: a friend at 2 (10 points), a neutral rider past
    /// 3 becomes a rival at 2 (10), relation 2 between 1 and 3 (5, 15), a
    /// rival between 1 and 4 (5, 20). Gives the points before the caps when
    /// the level rose (what `msg_aggression` is told for player 1's
    /// rider).
    pub fn tally(&mut self, hitter: (usize, usize), knocked: usize, kind: u8) -> Option<i32> {
        let r = &mut self.banks[hitter.0][hitter.1][knocked];
        let mut points = i32::from(r.points) + [1, 2, 4, 6][usize::from(kind.min(3))];
        let mut level = points / 5;
        let mut relation = r.relation;
        let rose = (i32::from(r.level) < level).then_some(points);
        if rose.is_some() {
            match relation {
                1 if level > 3 => (level, points, relation) = (2, 10, 3),
                0 if level > 2 => (level, points) = (2, 10),
                2 | 3 if level <= 0 => (level, points) = (1, 5),
                2 if level > 3 => (level, points) = (3, 15),
                3 if level > 4 => (level, points) = (4, 20),
                _ => {}
            }
        }
        *r = Rivalry { relation, level: level as i8, points: points as i8 };
        rose
    }

    /// `aggression_decay` (`0x155EC8`, as an event is set up outside World
    /// Circuit): for each rider in the race (bank, character), every record
    /// loses 3 points (not below 0) and its level is the points ÷ 5, with
    /// caps: a neutral past 3 becomes a rival at 2 (10 points), a friend
    /// past 2 stays at 2 (10), relation 2 at least 1 and past 3 at 3 (15),
    /// a rival down to 0 turns neutral at 3 (15) and past 4 stays at 4 (20).
    /// Gives each record's character and its points before the caps, in
    /// the walk's order (what `msg_aggression` is told in World Circuit).
    pub fn decay(&mut self, riders: &[(usize, usize)]) -> Vec<(usize, i32)> {
        let mut told = Vec::new();
        for &(bank, c) in riders {
            for (other, r) in self.banks[bank][c].iter_mut().enumerate() {
                let mut points = (i32::from(r.points) - 3).max(0);
                told.push((other, points));
                let mut level = points / 5;
                let mut relation = r.relation;
                match relation {
                    1 if level > 3 => (level, points, relation) = (2, 10, 3),
                    0 if level > 2 => (level, points) = (2, 10),
                    2 if level < 1 => level = 1,
                    2 if level > 3 => (level, points) = (3, 15),
                    3 if level == 0 => (level, points, relation) = (3, 15, 1),
                    3 if level > 4 => (level, points) = (4, 20),
                    _ => {}
                }
                *r = Rivalry { relation, level: level as i8, points: points as i8 };
            }
        }
        told
    }
}

/// The event's rival character (`location_rival`, `0x145750`), by the peak
/// of its course (the code's area: A and B peak 0, C and D peak 1, E peak 2):
/// Mac, Nate, Psymon, or Griff, Zoe, Elise when that is the player's.
pub fn event_rival(course: &str, player: usize) -> usize {
    match course.as_bytes().first() {
        Some(b'A' | b'B') => if player == 3 { 5 } else { 3 },
        Some(b'C' | b'D') => if player == 7 { 4 } else { 7 },
        Some(b'E') => if player == 8 { 6 } else { 8 },
        _ => 3,
    }
}

/// A location's course code ("ARA1"), from its splines' names
/// (`spline_ARA1_RAIL_wood_1003`).
pub fn course_code(world: &crate::collide::CollisionWorld, location: u8) -> Option<String> {
    let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for r in world.rails.rails.iter().filter(|r| r.location == location) {
        if let Some(code) = r.name.strip_prefix("spline_").and_then(|n| n.split('_').next()) {
            *counts.entry(code).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|&(_, n)| n).map(|(c, _)| c.to_string())
}

/// The punch and block anims' frames and markers 0, 1, 2 (`rider_attack`):
/// the block 0x142, the punches 0x143 and 0x144.
fn shape(anim: u16) -> (u16, [u16; 3]) {
    match anim {
        0x142 => (13, [4, 5, 4]),
        0x143 => (22, [8, 11, 5]),
        _ => (24, [9, 12, 7]),
    }
}

/// A punch or block on the rider's layer 1 (`rider_attack`, `0x1163B0`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fight {
    /// The block 0x142 or a punch 0x143/0x144, seconds into it (the anim
    /// update's, [`fight_advance`]), and held there (its rate 0) while wound
    /// up or blocking.
    pub anim: u16,
    pub time: f32,
    pub frozen: bool,
    /// Its rate otherwise (`+0x90`): the anim controller's when it started
    /// (`+0x1C`, `anim_start_clip`), 1 once let go (`rider_attack`,
    /// `state_ride_leave`).
    pub rate: f32,
    /// Its time before the last anim update (a marker just passed is one
    /// that update crossed), and the seconds since it started (its weight
    /// `+0x94` fades in from 0 over the record's 0.23 s).
    pub prev: f32,
    pub age: f32,
    /// Over it on layer 0 while held, and fading out once let go.
    pub hold: Option<Hold>,
    /// The punch's power (`+0x350`, 0–1) and the button it started from.
    pub power: f32,
    pub left: bool,
    /// Cached punch direction (`Rider+0x340`): captured at start and
    /// while held, retained when released through the contact window.
    pub direction: Vec3,
    /// The punches and blocks it was started over, fading out beneath it
    /// on layer 1, newest first.
    pub faded: [Option<Faded>; 2],
    /// Fading out (`0x313748`), the layer stopped or something else started
    /// on it ([`fade_layer1`]): its weight `+0x94` and the seconds left
    /// until it is 0 (`anim_fade_step`). It is then no longer layer 1's
    /// (the layer's id cleared or another's), so neither a punch nor a
    /// block to `rider_attack` and the layer's tests ([`Fight::on_layer`]);
    /// it plays on beneath, its end marker gone, held at its end.
    pub out: Option<(f32, f32)>,
    /// Played mirrored: the controller's flag (the stance) when it
    /// started, which `anim_start_clip` copies into the instance (`+0x80`)
    /// and it keeps. (Its root transform it keeps too, but over the spine
    /// and arms it moves no root bone.)
    pub mirror: bool,
    /// Where it started on layer 1's track ([`crate::anim::Clips::next_layer1`],
    /// stamped by the race as it starts).
    pub seq: u32,
}

/// A punch or block another was started over (`anim_start_clip`): it plays
/// on at its rate from where it stood, its weight `+0x94` going from where
/// its fade in had it to 0 over the 0.23 s blend, or the shorter time a
/// fade already under way had left (`0x313748`), and it goes there
/// (`anim_fade_step`); its end marker gone, it holds its last frame until
/// then.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Faded {
    pub anim: u16,
    pub time: f32,
    pub rate: f32,
    pub weight: f32,
    pub left: f32,
    /// Its mirror flag as it started ([`Fight::mirror`]).
    pub mirror: bool,
    /// Where it started on layer 1's track ([`Fight::seq`]).
    pub seq: u32,
}

impl Faded {
    /// Its weight (`anim_sub_weight`): `+0x94`, held under time / 0.23 and
    /// (length − time) / 0.33.
    pub fn weight(&self) -> f32 {
        let length = crate::fpu::mul(f32::from(shape(self.anim).0 - 1), crate::anim::FRAME_TIME);
        crate::anim::sub_weight(self.weight, self.time, length, FIGHT_BLEND, FIGHT_FADE_OUT)
    }

    /// A step of `dt` s: its time at its rate (held at its end), then its
    /// fade; false once it goes.
    fn step(&mut self, dt: f32) -> bool {
        let length = f32::from(shape(self.anim).0 - 1) / 30.0;
        self.time = crate::fpu::add(self.time, crate::fpu::mul(self.rate, dt)).min(length);
        !crate::anim::fade_step(&mut self.weight, &mut self.left, 0.0, dt)
    }
}

/// Over a punch wound up or a block held, on layer 0 (`rider_attack`): the
/// held block 0x145 or a wind-up 0x146/0x147 (looping; their records have
/// no fade-in or fade-out times), seconds into it, its weight (`+0x94`:
/// the wind-up's the punch's power, the held block's the block's own as
/// it fades in, whose fade it copies), and once let go the seconds left
/// of its stop (`anim_layer_stop`, 0.1 s).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hold {
    pub anim: u16,
    pub time: f32,
    pub weight: f32,
    pub out: Option<f32>,
    /// Its mirror flag as it started ([`Fight::mirror`]).
    pub mirror: bool,
}

/// The blend time of the anims' records 0x142–0x147, and the punches' and
/// block's fade-in and fade-out (`+0x14`, `+0x18`).
pub const FIGHT_BLEND: f32 = 0.23;
const FIGHT_FADE_OUT: f32 = 0.33;

/// What lets a wind-up or held block go (`rider_attack`, `state_ride_leave`:
/// `anim_layer_stop` on layer 0).
const HOLD_STOP: f32 = 0.1;

impl Fight {
    /// Started over `old`, if one plays (`anim_play_id(−1, …, 1)`): it
    /// fades in from 0 over the 0.23 s blend while what was on layer 1
    /// fades out over it ([`Faded`]); a wind-up still stopping fades on on
    /// its own layer. At the anim controller's rate `rate`, mirrored by its
    /// flag `mirror`.
    fn new(anim: u16, left: bool, old: Option<Fight>, rate: f32, mirror: bool) -> Self {
        let mut faded = [None; 2];
        if let Some(o) = old {
            // The older ones keep the shorter time left; past two the
            // oldest goes (two punches or blocks restart within 0.23 s at
            // most: a block after its marker 1, 5/30 s in).
            let left = o.out.map_or(FIGHT_BLEND, |(_, left)| left.min(FIGHT_BLEND));
            faded[0] = Some(Faded { anim: o.anim, time: o.time, rate: if o.frozen { 0.0 } else { o.rate }, weight: o.fade_weight(), left, mirror: o.mirror, seq: o.seq });
            faded[1] = o.faded[0].map(|f| Faded { left: f.left.min(FIGHT_BLEND), ..f });
        }
        Fight { anim, time: 0.0, frozen: false, rate, prev: 0.0, age: 0.0, hold: old.and_then(|o| o.hold).filter(|h| h.out.is_some()), power: 0.0, left, direction: old.map_or(Vec3::ZERO, |o| o.direction), faded, out: None, mirror, seq: 0 }
    }

    /// Layer 1's punch or block (its category 0xD or 3): not fading out.
    pub fn on_layer(&self) -> bool {
        self.out.is_none()
    }

    /// Its weight `+0x94` alone: faded in over the blend from its start,
    /// or fading out.
    fn fade_weight(&self) -> f32 {
        self.out.map_or((self.age / FIGHT_BLEND).min(1.0), |(w, _)| w)
    }

    /// Fades out over `over` s, with those it was started over, each over
    /// the shorter of that and what a fade-out under way has left
    /// (`0x313748`, on every instance on the layer).
    fn fade_out(&mut self, over: f32) {
        self.out = Some(match self.out {
            Some((w, left)) => (w, left.min(over)),
            None => (self.fade_weight(), over),
        });
        for f in self.faded.iter_mut().flatten() {
            f.left = f.left.min(over);
        }
    }

    fn passed(&self, k: usize) -> bool {
        self.time >= f32::from(shape(self.anim).1[k]) / 30.0
    }

    /// Marker `k` crossed by the last anim update (`0x1446A0` and
    /// `0x1446B8` on the instance's marker bits).
    fn just_passed(&self, k: usize) -> bool {
        let m = f32::from(shape(self.anim).1[k]) / 30.0;
        self.prev < m && self.time >= m
    }

    /// A punch between its markers 0 and 1: it lands.
    pub fn hitting(&self) -> bool {
        self.anim != 0x142 && self.passed(0) && !self.passed(1)
    }

    /// The block between its markers 0 and 1.
    pub fn blocking(&self) -> bool {
        self.anim == 0x142 && self.passed(0) && !self.passed(1)
    }

    /// A punch (category 0xD), at any point.
    pub fn punching(&self) -> bool {
        self.anim != 0x142
    }

    /// Its length (s): its frames less one, / 30.
    fn length(&self) -> f32 {
        crate::fpu::mul(f32::from(shape(self.anim).0 - 1), crate::anim::FRAME_TIME)
    }

    /// Its weight on layer 1 (`anim_sub_weight`): its fade in (or out),
    /// held under time / 0.23 and (length − time) / 0.33, so a punch wound
    /// up at its marker 2 stands at 0.8.
    pub fn weight(&self) -> f32 {
        crate::anim::sub_weight(self.fade_weight(), self.time, self.length(), FIGHT_BLEND, FIGHT_FADE_OUT)
    }

    /// Its clip, and its hold's: the block 0x142 clip 0 (held, 0x145, clip
    /// 1), the punches 0x143 and 0x144 clips 4 and 2 (their wind-ups 0x146
    /// and 0x147 clips 5 and 3).
    pub fn clip(anim: u16) -> usize {
        [0, 4, 2, 1, 5, 3][usize::from(anim.clamp(0x142, 0x147) - 0x142)]
    }

    /// Let go: the punch or block plays on (rate 1) and its hold stops,
    /// over 0.1 s or what is left of a stop already under way (`0x313748`).
    pub fn let_go(&mut self) {
        (self.frozen, self.rate) = (false, 1.0);
        if let Some(h) = &mut self.hold {
            h.out = Some(h.out.map_or(HOLD_STOP, |o| o.min(HOLD_STOP)));
        }
    }
}

/// `rider_attack` (`0x1163B0`), from the riding state's step (late, before
/// the reaction and the glances) and the fall's (first), with the attack
/// buttons `left` (`AttackLeft`, L1/L2) and `right` (R1/R2). A block held
/// past its marker 2 holds (rate 0) under the held block, let go it plays
/// on; a punch held by its own button past its marker 2 holds under its
/// wind-up, the power rising, let go it plays on. Then one button alone
/// punches (not while punching short of marker 1 or blocking between
/// markers 0 and 1), both block (not while hitting or blocking short of
/// marker 1). Whether a punch or block plays (layer 1's category 0xD or
/// 3), which its callers read.
pub fn attack(board: &mut Board, left: bool, right: bool) -> bool {
    let (flag, scale) = (board.stance(), board.time_scale);
    // Physics frame X (`Rider+0x1A0`), not the drawn model's side.
    let side = board.frame_forward().cross(board.up);
    // Layer 1's punch or block, not one fading out beneath what came after.
    if let Some(f) = board.fight.as_mut().filter(|f| f.on_layer()) {
        if f.anim == 0x142 {
            if !(left && right) {
                f.let_go();
            } else if f.just_passed(2) {
                f.frozen = true;
                f.hold = Some(Hold { anim: 0x145, time: 0.0, weight: (f.age / FIGHT_BLEND).min(1.0), out: None, mirror: flag });
            }
        } else {
            let punch_left = f.anim == if flag { 0x143 } else { 0x144 };
            let held = (right && !left && !punch_left) || (left && !right && punch_left);
            if held {
                f.direction = if punch_left { -side } else { side };
                if f.just_passed(2) {
                    f.frozen = true;
                    f.hold = Some(Hold { anim: if f.anim == 0x143 { 0x146 } else { 0x147 }, time: 0.0, weight: 0.0, out: None, mirror: flag });
                }
                // While the wind-up is layer 0's anim (category 0xD) the
                // power rises (`+0x300` × 0.0111 a step) and is its weight.
                if let Some(h) = &mut f.hold
                    && h.anim != 0x145
                    && h.out.is_none()
                {
                    f.power = approach(f.power, 1.0, 0.011_111_112 * scale);
                    h.weight = f.power;
                }
            } else {
                f.let_go();
            }
        }
    }
    let (old, f) = (board.fight, board.fight.filter(Fight::on_layer));
    if left != right {
        if f.is_some_and(|f| f.blocking() || f.punching() && !f.passed(1)) {
            return true;
        }
        // The right button punches right (0x143), the left left (0x144),
        // swapped with the stance flag.
        let anim = if right != flag { 0x143 } else { 0x144 };
        let mut punch = Fight::new(anim, left, old, board.anim.rate, flag);
        punch.direction = if left { -side } else { side };
        board.fight = Some(punch);
    } else if left && right {
        if f.is_some_and(|f| f.hitting() || f.anim == 0x142 && !f.passed(1)) {
            return true;
        }
        board.fight = Some(Fight::new(0x142, false, old, board.anim.rate, flag));
    }
    board.fight.is_some_and(|f| f.on_layer())
}

/// Layer 1 stopped (`anim_layer_stop`: the air state's exit, a stall's
/// start, an Uber grind's) or a grab's overlay, a reaction or a glance
/// started on it (`anim_start_clip`), each fading out what is there over
/// `over` s (`0x313748`): a punch or block there fades out, with those it
/// was started over, and is no longer layer 1's. (Those stops of layer 0
/// find a hold already stopping: the riding state's leave let it go.)
pub fn fade_layer1(board: &mut Board, over: f32) {
    if let Some(f) = &mut board.fight {
        f.fade_out(over);
    }
}

/// The anim update for a punch or block (`anim_track_advance`, after the
/// physics, before the pose): its time at its rate (none while held), its
/// hold's time, the held block's weight following the block's fade in, a
/// stopping hold's fade to 0 (gone there), and the punch gone at its end.
pub fn fight_advance(board: &mut Board, dt: f32) {
    if let Some(f) = &mut board.fight
        && !f.advance(dt)
    {
        board.fight = None;
    }
}

impl Fight {
    /// [`fight_advance`]'s step; false once it has played out, or faded
    /// out with its hold gone.
    fn advance(&mut self, dt: f32) -> bool {
        self.prev = self.time;
        if !self.frozen {
            self.time = crate::fpu::add(self.time, crate::fpu::mul(self.rate, dt));
        }
        self.age += dt;
        let age = self.age;
        if let Some(h) = &mut self.hold {
            h.time = crate::fpu::add(h.time, dt);
            match &mut h.out {
                Some(left) => {
                    if crate::anim::fade_step(&mut h.weight, left, 0.0, dt) {
                        self.hold = None;
                    }
                }
                None if h.anim == 0x145 => h.weight = (age / FIGHT_BLEND).min(1.0),
                None => {}
            }
        }
        // Those it was started over fade on beneath it.
        let mut faded = self.faded.into_iter().flatten().filter_map(|mut o| o.step(dt).then_some(o));
        self.faded = [faded.next(), faded.next()];
        let length = self.length();
        match &mut self.out {
            // Its end marker gone, it holds its last frame until faded out;
            // a hold on layer 0 plays on until its own stop.
            Some((w, left)) => {
                self.time = self.time.min(length);
                let gone = crate::anim::fade_step(w, left, 0.0, dt) || *left <= 0.0;
                !gone || self.hold.is_some()
            }
            None => self.frozen || self.time < length,
        }
    }
}

/// The punch or block's layers for the pose: layer 1's (clip, time,
/// weight), and over it layer 0's hold (looping); then the punches and
/// blocks fading out beneath it on layer 1; all over the spine and arms
/// (`Rider+0x8C0`).
#[allow(clippy::type_complexity)]
pub fn fight_layers(fight: Option<Fight>) -> ([Option<(usize, f32, f32)>; 2], [Option<(usize, f32, f32)>; 2]) {
    let Some(f) = fight else { return ([None, None], [None, None]) };
    let faded = f.faded.map(|o| o.map(|o| (Fight::clip(o.anim), o.time, o.weight())));
    ([Some((Fight::clip(f.anim), f.time, f.weight())), f.hold.map(|h| (Fight::clip(h.anim), h.time, h.weight))], faded)
}

/// Where [`fight_layers`]' layer-1 anims started on the track: the punch
/// or block, then those fading out beneath it.
pub fn fight_seqs(fight: Option<Fight>) -> [u32; 3] {
    let Some(f) = fight else { return [0; 3] };
    [f.seq, f.faded[0].map_or(0, |o| o.seq), f.faded[1].map_or(0, |o| o.seq)]
}

/// The mirror flags of [`fight_layers`]' anims, each as it started.
pub fn fight_mirrors(fight: Option<Fight>) -> ([bool; 2], [bool; 2]) {
    let Some(f) = fight else { return ([false; 2], [false; 2]) };
    ([f.mirror, f.hold.is_some_and(|h| h.mirror)], f.faded.map(|o| o.is_some_and(|o| o.mirror)))
}

/// The wobble's anims (state 3): (anim, clip, frames). 0x37 knocked from
/// ahead, 0x38 from behind, 0x39/0x3B from the sides, 0x3A/0x3C stumbling.
pub fn wobble_clip(anim: u16) -> (usize, u16) {
    let i = usize::from(anim.clamp(0x37, 0x3C) - 0x37);
    (204 + i, [16, 16, 16, 24, 16, 16][i])
}

/// A knock that took (from 40 cm/s, the rider not already crashing):
/// whom it knocked, who by, whether by a punch, and whether it crashed; what
/// `rider_knock`'s rivalry events (`0x10E228`, `0x10E3A8`, `0x10E2E8`,
/// `0x10E468`) record, and what makes their sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Knocked {
    pub rider: usize,
    pub by: usize,
    pub punch: bool,
    pub crashed: bool,
}

/// A knock (`rider_knock`, `0x107E70`): the impulse `p` (cm/s, held within
/// ±555.6) along `dir`; from 40 the rider wobbles, beyond 600 it crashes.
/// `rand` is the game's generator ([`crate::rand`]). Returns whether it crashed.
pub fn knock(board: &mut Board, p: f32, dir: Vec3, by: Option<usize>, rand: &mut Rand) -> bool {
    knock_took(board, p, dir, by, 0.0, rand).unwrap_or(false)
}

/// [`knock`], telling apart a knock that took (`Some`, whether it crashed)
/// from one too soft to count. A crash asks a snow puff with its record
/// (`rider_crash`): the clamped impulse at the root + `dir` × `distance`
/// (the rows' distance to the knocking rider), along `dir`.
fn knock_took(board: &mut Board, p: f32, dir: Vec3, by: Option<usize>, distance: f32, rand: &mut Rand) -> Option<bool> {
    // Not in the finish state (10).
    if board.finish.is_some() {
        return None;
    }
    // In VU0's arithmetic (`0x107EE0`–`0x107F88`).
    use crate::fpu::{add3, dot3, scale3, sub3};
    let mut size = p.abs();
    let push = scale3(dir, p.clamp(-555.55554, 555.55554));
    if board.on_ground() {
        // In the ground normal's plane (`+0x370`).
        board.vel = add3(board.vel, sub3(push, scale3(board.normal, dot3(push, board.normal))));
    } else {
        board.vel = add3(board.vel, push);
        // In the air (mode 1, or tumbling in it) the landing's search
        // starts again (`predictor_start`), and lifting the rider (along
        // the frame's up, `+0x1C0`) counts as none; on a rail, held or in
        // a stall's arc, neither.
        let mode = board.physics_mode();
        if mode == crate::board::Mode::Air || (mode == crate::board::Mode::Tumble && board.tumble_mode.air) {
            board.predict();
            if dir.dot(board.up) * p > 0.0 {
                size = 0.0;
            }
        }
    }
    // Neither tumbling (mode 2) nor resetting (state 9) wobbles or crashes.
    if board.crash.is_some() || board.reset.is_some() || size < 39.995327 {
        return None;
    }
    let _ = by;
    // No Knockdowns: the size taken as the crash's threshold, so a knock
    // that counts only wobbles.
    if board.no_knockdowns {
        size = 599.974;
    }
    // The wobble and the crash read the direction as given, unsigned (both
    // riders of a bump get the same, `rider_contact`), and the wobble the
    // clamped impulse (`rider_knock`'s record for `rider_bump`: +0x20, +0x30).
    if size <= 599.974 {
        bump(board, dir, p.clamp(-555.55554, 555.55554), rand);
        return Some(false);
    }
    let axes = board.posed.model_rot.map_or_else(|| Axes::drawn(board.heading, board.normal, 0.0, 0.0, 0.0), Axes::model);
    let anim = crash::knock_anim(&axes, dir, board.speed(), rand);
    board.outbox.puffs.push(crate::board::PuffAsk { strength: p.clamp(-555.55554, 555.55554).abs(), place: board.pos + dir * distance, normal: dir });
    board.start_crash(anim);
    Some(true)
}

/// The wobble (`rider_bump`, `0x108388`), only on the snow or a rail: by
/// where the knock came from; from the side, slow into it but riding fast
/// off a rail, a stumble that kicks the ground spin.
pub(crate) fn bump(board: &mut Board, n: Vec3, into: f32, rand: &mut Rand) {
    // Riding, pressing, crouching or grinding (states 0, 1, 2, 7; the press
    // ends, `press_end_pivot`, which the tricks do on seeing the wobble),
    // not already wobbling (state 3).
    let riding = board.crash.is_none() && board.stall.is_none() && board.gate.is_none() && board.reset.is_none() && board.finish.is_none() && !board.fall.falling;
    if !board.grounded || !riding || board.anim.wobble.is_some() {
        return;
    }
    // The physics frame's forward and side (`+0x1B0`, `+0x1A0`), which
    // pitch with its up, not the heading in the ground's plane; the dots
    // by the VU0, the spin's kick by `mul.s`/`add.s` (`0x108388`).
    use crate::fpu::{dot3, fadd, mul, vlen};
    let (side, fwd) = board.frame_axes();
    let d = dot3(fwd, n);
    let anim = if 0.707_106_77 < d {
        0x37
    } else if d < -0.707_106_77 {
        0x38
    } else {
        let s = dot3(side, n);
        let s = if board.stance() { -s } else { s };
        if board.human && std::env::var_os("DBG_BUMP").is_some() { println!("DBGB n {n:?} side {side:?} fwd {fwd:?} s {s} into {into} flag {}", board.stance()); }
        if into < 1111.1111 && 1388.8889 < vlen(board.vel) && board.rail.is_none() {
            let spin = board.ground_spin;
            if spin.abs() < 6.283_185_5 {
                let r = rand.draw();
                let (k, c) = if spin < 0.0 { ((r % 3) as f32, -PI) } else if 0.0 < spin { ((r % 3) as f32, PI) } else { ((r % 5) as f32 - 2.0, PI) };
                board.ground_spin = fadd(spin, mul(k, c));
            }
            if s < 0.0 { 0x3A } else { 0x3C }
        } else if s < 0.0 {
            0x39
        } else {
            0x3B
        }
    };
    board.anim.wobble = Some((anim, 0.0));
    board.anim.wobble_end = false;
    // State 3 replaces the crouch (state 2) the jump may have started: the
    // port's crouch is its charge, which no release ends now (no ollie
    // while wobbling), so it goes with the state.
    board.charge = 0.0;
}

/// Two riders' contact (`rider_contact`, `0x107888`), once a tick: bodies
/// overlapping push apart and, at most every 4 ticks, trade a knock along
/// the contact ([`contact`]); a punch in its window knocks a rider beside
/// it on its side unless that one blocks ([`punch_on`]). `cool` holds the
/// pair's ticks to wait for its next bump. `distance` is the riders' rows' distance
/// between them (`Rider+0x08` + 0x24 × the other's index, kept both ways),
/// which a knock's crash places its snow puff by.
pub struct Pair<'a> {
    pub a: &'a mut Board,
    pub b: &'a mut Board,
    pub ia: usize,
    pub ib: usize,
    pub cool: &'a mut u32,
    pub distance: f32,
}

/// The ticks a pair's bump, or one rider's punch on another, waits after
/// the last: `rider_contact` takes either while the row's tick of the last
/// (`+0x10`, `+0x18`) is under the game tick − 3 (`0x107AFC`, `0x107BF0`),
/// so the next comes 4 ticks after it. `contact` counts it down once a
/// tick, before testing.
pub const COOLDOWN: u32 = 4;

/// The body sphere: its centre this far above the feet and its radius (cm).
const BODY_HEIGHT: f32 = 90.0;
const BODY_RADIUS: f32 = 35.0;

/// A rider's body for the bumps: its sphere tree's spheres (all ten, the
/// masks ignored) and its bound, or the port's one sphere without a pose.
fn body(b: &Board) -> (Vec<(Vec3, f32)>, (Vec3, f32)) {
    spheres_of(b.tree_now().as_ref().map(|t| &t[..]), b.pos, b.normal, b.size())
}

/// [`body`] from the tree's centres (none: the one sphere at `pos` along
/// `normal`) and the model's size.
fn spheres_of(tree: Option<&[Vec3]>, pos: Vec3, normal: Vec3, size: f32) -> (Vec<(Vec3, f32)>, (Vec3, f32)) {
    match tree {
        Some(tree) if !tree.is_empty() => {
            let spheres: Vec<_> = tree.iter().zip(crate::pose::SPHERES).map(|(c, (_, r))| (*c, r)).collect();
            let bound = (spheres[0].0, crate::fpu::mul(crate::pose::BOUND, size));
            (spheres, bound)
        }
        _ => {
            let c = pos + normal * BODY_HEIGHT;
            (vec![(c, BODY_RADIUS)], (c, BODY_RADIUS))
        }
    }
}

/// Two riders' trees against each other (`0x329A60`): the bounds first,
/// then each sphere of the first against the second's bound and then each
/// of the second's spheres; the **first** pair touching, in that order, not
/// the deepest, gives the push u × (r_i + r_j − d), u the unit direction
/// from sphere i to j.
fn bodies_touch(a: &Board, b: &Board) -> Option<Vec3> {
    let ((sa, ba), (sb, bb)) = (body(a), body(b));
    trees_touch(&sa, ba, &sb, bb)
}

/// [`bodies_touch`] on the bodies' spheres and bounds.
fn trees_touch(sa: &[(Vec3, f32)], ba: (Vec3, f32), sb: &[(Vec3, f32)], bb: (Vec3, f32)) -> Option<Vec3> {
    // In the game's arithmetic: two spheres apart when (r_i + r_j)² < d · d
    // (`add.s`, `mul.s`, the VU0's dot); touching, u = d × `vrsqrt`(d · d)
    // and the push u × ((r_i + r_j) − `sqrt.s`(d · d)).
    use crate::fpu::{dot3, fadd, fsub, mul, scale3, sub3, vrsqrt};
    let apart = |ci: Vec3, ri: f32, cj: Vec3, rj: f32| {
        let d = sub3(cj, ci);
        let r = fadd(rj, ri);
        let dd = dot3(d, d);
        (mul(r, r) < dd, d, r, dd)
    };
    if apart(ba.0, ba.1, bb.0, bb.1).0 {
        return None;
    }
    for &(ci, ri) in sa {
        if apart(ci, ri, bb.0, bb.1).0 {
            continue;
        }
        for &(cj, rj) in sb {
            let (far, d, r, dd) = apart(ci, ri, cj, rj);
            if !far && 1e-6 < dd {
                let u = scale3(d, vrsqrt(dd));
                return Some(scale3(u, fsub(r, crate::fpu::fsqrt(dd))));
            }
        }
    }
    None
}

/// The pair's bump in the post-step of the first of them (`a`): the bodies
/// pushed apart and, once the cooldown allows, the knocks. Returns the
/// knocks that took.
pub fn contact(p: Pair, rand: &mut Rand) -> Vec<Knocked> {
    let Pair { a, b, ia, ib, cool, distance } = p;
    let mut knocks = Vec::new();
    *cool = cool.saturating_sub(1);
    if let Some(push) = bodies_touch(a, b) {
        // In the game's arithmetic (`0x1079CC`–`0x107BC0`): the push × ∓0.55
        // (`vmulx`), a grounded rider's along its normal taken away, each
        // rider moved by its own; the knock's direction the push ×
        // `vrsqrt` of its length², k = (v_b · n − v_a · n) / (m_a + m_b).
        use crate::fpu::{dot3, fadd, fdiv, fsub, mul, scale3, sub3, vrsqrt};
        let flat = |v: Vec3, board: &Board| if board.on_ground() { sub3(v, scale3(board.normal, dot3(v, board.normal))) } else { v };
        let (pa, pb) = (flat(scale3(push, -0.55), a), flat(scale3(push, 0.55), b));
        a.rider_move(pa);
        b.rider_move(pb);
        if *cool == 0 {
            // Spheres just touching push by nothing: the VU0's 1/√0 is
            // its largest float, which the zero vector keeps zero.
            let len2 = dot3(push, push);
            let n = if len2 == 0.0 { Vec3::ZERO } else { scale3(push, vrsqrt(len2)) };
            let (ma, mb) = (mass(a), mass(b));
            let k = fdiv(fsub(dot3(b.vel, n), dot3(a.vel, n)), fadd(ma, mb));
            if let Some(crashed) = knock_took(a, mul(mb, k), n, Some(ib), distance, rand) {
                knocks.push(Knocked { rider: ia, by: ib, punch: false, crashed });
            }
            if let Some(crashed) = knock_took(b, mul(-ma, k), n, Some(ia), distance, rand) {
                knocks.push(Knocked { rider: ib, by: ia, punch: false, crashed });
            }
            *cool = COOLDOWN;
        }
    }
    knocks
}

/// The attacker's punch on one other rider, in the attacker's own
/// post-step (`rider_contact` tests only its own rider's punch, against
/// each other rider after that one's bump test, whichever rider's post-step
/// tested the bump). `cool` counts the attacker's last punch on this victim.
pub fn punch_on(attacker: &Board, victim: &mut Board, ia: usize, iv: usize, cool: &mut u32, distance: f32, rand: &mut Rand) -> Option<Knocked> {
    *cool = cool.saturating_sub(1);
    punch(attacker, victim, ia, cool, distance, rand).map(|crashed| Knocked { rider: iv, by: ia, punch: true, crashed })
}

/// A punch in its window landing (`rider_contact`, its attack part): on a
/// rider 150 cm or nearer on the punch's side, not blocking, a knock of
/// (1 + 3 × the attacker's toughness, `0x149038`) × (power + 0.5) × 600
/// toward it (half the attacker's travel when moving).
fn punch(attacker: &Board, victim: &mut Board, i_att: usize, cool: &mut u32, distance: f32, rand: &mut Rand) -> Option<bool> {
    // Layer 1's punch and block only: one fading out is no longer either.
    let f = attacker.fight.filter(|f| f.on_layer() && f.hitting())?;
    if *cool > 0 || victim.fight.is_some_and(|f| f.on_layer() && f.blocking()) {
        return None;
    }
    let (impulse, along) = punch_aim(attacker, &f, victim.pos)?;
    let took = knock_took(victim, impulse, along, Some(i_att), distance, rand);
    *cool = COOLDOWN;
    took
}

/// A punch's knock on a rider at `victim` (its impulse and direction), if
/// that one is in reach on the punch's side.
fn punch_aim(attacker: &Board, f: &Fight, victim: Vec3) -> Option<(f32, Vec3)> {
    let to = victim - attacker.pos;
    let len = to.length();
    if !(0.001..=150.0).contains(&len) {
        return None;
    }
    let mut along = to / len;
    if along.dot(f.direction) <= 0.0 {
        return None;
    }
    let speed = attacker.vel.length();
    if speed > 0.001 {
        along = along * 0.5 + attacker.vel / speed * 0.5;
    }
    let impulse = (3.0001144 * attacker.stats.toughness() + 1.0) * (f.power + 0.5) * 599.974;
    Some((impulse, along))
}

/// Another machine's rider as this machine's rider meets it: the `online`
/// mod's bumping (`docs/online.md`, *Bumping*), never the game's. What
/// [`contact`] and [`punch`] read of the other rider, sent with its
/// snapshots: its place, its sphere tree's centres (none: the one sphere),
/// its size, ground normal, velocity (cm/s) and mass ([`mass`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Body {
    pub pos: Vec3,
    pub tree: Vec<Vec3>,
    pub size: f32,
    pub normal: Vec3,
    pub vel: Vec3,
    pub mass: f32,
}

impl Body {
    /// `b`'s body as the contact reads it.
    pub fn of(b: &Board) -> Body {
        Body { pos: b.pos, tree: b.tree_now().map(Vec::from).unwrap_or_default(), size: b.size(), normal: b.normal, vel: b.vel, mass: mass(b) }
    }

    /// The body carried along `d` (a snapshot's age, extrapolated).
    pub fn carried(&self, d: Vec3) -> Body {
        Body { pos: self.pos + d, tree: self.tree.iter().map(|c| *c + d).collect(), ..self.clone() }
    }
}

/// A contact with a [`Body`]: what it did to our rider (a knock that took:
/// whether it crashed) and the knock the other rider takes on its own
/// machine, its impulse along a direction ([`take_knock`]); neither while
/// the pair's cooldown runs (the bodies only pushed apart).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForeignHit {
    pub ours: Option<bool>,
    pub theirs: Option<(f32, Vec3)>,
    pub punch: bool,
}

/// [`contact`] of our rider `a` with another machine's rider: our rider
/// pushed out by its share only (the other machine moves its own), and,
/// once `cool` allows, our knock and the other's, each as [`contact`]
/// works them out (the other's to send, not applied here). None without a
/// touch.
pub fn contact_body(a: &mut Board, other: &Body, cool: &mut u32, rand: &mut Rand) -> Option<ForeignHit> {
    use crate::fpu::{dot3, fadd, fdiv, fsub, mul, scale3, sub3, vrsqrt};
    *cool = cool.saturating_sub(1);
    let (sa, ba) = body(a);
    let (sb, bb) = spheres_of(Some(&other.tree), other.pos, other.normal, other.size);
    let push = trees_touch(&sa, ba, &sb, bb)?;
    let pa = scale3(push, -0.55);
    let pa = if a.on_ground() { sub3(pa, scale3(a.normal, dot3(pa, a.normal))) } else { pa };
    a.rider_move(pa);
    if *cool > 0 {
        return Some(ForeignHit { ours: None, theirs: None, punch: false });
    }
    let len2 = dot3(push, push);
    let n = if len2 == 0.0 { Vec3::ZERO } else { scale3(push, vrsqrt(len2)) };
    let (ma, mb) = (mass(a), other.mass);
    let k = fdiv(fsub(dot3(other.vel, n), dot3(a.vel, n)), fadd(ma, mb));
    let distance = (other.pos - a.pos).length();
    let ours = knock_took(a, mul(mb, k), n, None, distance, rand);
    *cool = COOLDOWN;
    Some(ForeignHit { ours, theirs: Some((mul(-ma, k), n)), punch: false })
}

/// [`punch`] of our rider on another machine's: the knock it gives, for
/// the other machine to take ([`take_knock`], which tells whether that
/// rider blocks). `cool` counts our last punch on it.
pub fn punch_body(attacker: &Board, victim: &Body, cool: &mut u32) -> Option<ForeignHit> {
    *cool = cool.saturating_sub(1);
    let f = attacker.fight.filter(|f| f.on_layer() && f.hitting())?;
    if *cool > 0 {
        return None;
    }
    let theirs = punch_aim(attacker, &f, victim.pos)?;
    *cool = COOLDOWN;
    Some(ForeignHit { ours: None, theirs: Some(theirs), punch: true })
}

/// A knock another machine's rider gave ours ([`contact_body`]'s or
/// [`punch_body`]'s), taken as [`knock`] takes one; a punch not while ours
/// blocks. Whether it took, and crashed.
pub fn take_knock(board: &mut Board, impulse: f32, dir: Vec3, punch: bool, rand: &mut Rand) -> Option<bool> {
    if punch && board.fight.is_some_and(|f| f.on_layer() && f.blocking()) {
        return None;
    }
    knock_took(board, impulse, dir, None, 0.0, rand)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_released_punch_contacts_along_its_cached_start_direction() {
        let world = crate::collide::Builder::default().build(2000.0);
        for goofy in [false, true] {
            for left in [false, true] {
                let mut attacker = Board::spawn(&world, Vec3::ZERO, Vec3::X);
                attacker.goofy = goofy;
                attack(&mut attacker, left, !left);
                let direction = if left { Vec3::Y } else { -Vec3::Y };
                assert_eq!(attacker.fight.unwrap().direction, direction);
                attacker.heading = Vec3::Y;
                attack(&mut attacker, false, false);
                attacker.fight.as_mut().unwrap().time = 10.0 / 30.0;
                assert_eq!(attacker.fight.unwrap().direction, direction);
                let mut victim = Board::spawn(&world, -direction * 100.0, Vec3::X);
                let mut cool = 0;
                let mut rand = Rand::default();
                let before = rand;
                assert_eq!(punch(&attacker, &mut victim, 0, &mut cool, 100.0, &mut rand), None);
                assert_eq!((cool, rand), (0, before));
                victim.pos = direction * 100.0;
                punch(&attacker, &mut victim, 0, &mut cool, 100.0, &mut rand);
                assert_eq!(cool, COOLDOWN);
            }
        }
    }

    #[test]
    fn held_punches_refresh_frame_direction_before_and_during_windup() {
        let world = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        attack(&mut b, false, true);
        // The physics frame's up differs from the contact normal.
        b.up = Vec3::Y;
        attack(&mut b, false, true);
        assert_eq!(b.fight.unwrap().direction, Vec3::Z);
        assert!(!b.fight.unwrap().frozen);
        b.fight.as_mut().unwrap().time = f32::from(shape(b.fight.unwrap().anim).1[2]) / 30.0;
        b.heading = Vec3::Z;
        attack(&mut b, false, true);
        assert!(b.fight.unwrap().frozen);
        assert_eq!(b.fight.unwrap().direction, -Vec3::X);
        b.heading = Vec3::X;
        attack(&mut b, false, false);
        assert_eq!(b.fight.unwrap().direction, -Vec3::X);
    }

    #[test]
    fn held_button_and_cached_sign_follow_current_animation_and_stance() {
        let world = crate::collide::Builder::default().build(2000.0);
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        b.goofy = false;
        attack(&mut b, false, true);
        assert_eq!(b.fight.unwrap().anim, 0x143);
        b.switch = true;
        b.heading = Vec3::Y;
        // The same anim now belongs to the other button. Its held branch
        // refreshes the sign using the live stance, not its start button.
        attack(&mut b, true, false);
        assert_eq!(b.fight.unwrap().direction, -Vec3::X);
        assert_eq!(b.fight.unwrap().anim, 0x143);
    }

    use super::*;

    #[test]
    fn a_tap_punches_and_holding_winds_it_up() {
        let w = {
            let h = 100_000.0;
            let mut b = crate::collide::Builder::default();
            b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
            b.build(2000.0)
        };
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let tick = |b: &mut Board, left, right| {
            attack(b, left, right);
            fight_advance(b, 1.0 / 60.0);
        };
        tick(&mut b, false, true);
        let mut window = false;
        for _ in 0..50 {
            tick(&mut b, false, false);
            window |= b.fight.is_some_and(|f| f.hitting());
        }
        assert!(window && b.fight.is_none());
        // Held, the left punch (0x144) winds up past its marker 2 (frame 7)
        // and powers up.
        for _ in 0..91 {
            tick(&mut b, true, false);
        }
        let f = b.fight.expect("still winding up");
        assert!(f.anim == 0x144 && f.frozen && f.power > 0.8 && (f.time - 15.0 / 60.0).abs() < 1e-5, "{f:?}");
        assert!(f.hold.is_some_and(|h| h.anim == 0x147 && h.weight == f.power), "{f:?}");
        // Let go, it plays on and the wind-up stops over 0.1 s (six steps
        // and the float's leftover).
        for _ in 0..7 {
            tick(&mut b, false, false);
        }
        let f = b.fight.expect("playing on");
        assert!(!f.frozen && f.hold.is_none() && f.weight() > 0.5, "{f:?}");
    }

    #[test]
    fn a_punch_over_another_fades_it_out() {
        let tick = |f: &mut Option<Fight>, dt: f32| {
            if f.as_mut().is_some_and(|f| !f.advance(dt)) {
                *f = None;
            }
        };
        let dt = 1.0 / 60.0;
        // A right punch past its marker 1 (frame 11), faded in.
        let mut f = Some(Fight::new(0x143, false, None, 1.0, false));
        for _ in 0..23 {
            tick(&mut f, dt);
        }
        let old = f.expect("playing");
        assert!(old.passed(1) && old.faded == [None, None]);
        // A left punch started over it: the new one from 0, the old one on
        // beneath it from where it stood, fading out over 0.23 s.
        f = Some(Fight::new(0x144, true, f, 1.0, false));
        let o = f.and_then(|f| f.faded[0]).expect("fading");
        assert!(o.anim == 0x143 && o.time == old.time && o.weight == 1.0 && o.left == FIGHT_BLEND);
        let layers = fight_layers(f);
        assert!(layers.0[0].is_some_and(|l| l.2 == 0.0) && layers.1[0].is_some_and(|l| l.0 == 4 && l.2 > 0.0));
        // Halfway, the two weigh about the same; at 0.23 s the old one goes.
        for _ in 0..7 {
            tick(&mut f, dt);
        }
        let (new, out) = (f.unwrap().weight(), f.unwrap().faded[0].unwrap().weight());
        assert!((new - 0.5).abs() < 0.05 && (out - 0.5).abs() < 0.05, "{new} {out}");
        for _ in 0..7 {
            tick(&mut f, dt);
        }
        assert!(f.is_some_and(|f| f.faded == [None, None]), "{f:?}");
        // At the controller's rate it started at, until let go (then 1).
        let mut slow = Fight::new(0x143, false, None, 0.5, false);
        slow.advance(dt);
        assert_eq!(slow.time, crate::fpu::mul(0.5, dt));
        slow.let_go();
        slow.advance(dt);
        assert_eq!(slow.time, crate::fpu::add(crate::fpu::mul(0.5, dt), dt));
    }

    #[test]
    fn the_layer_stopping_fades_a_punch_out() {
        let world = w_flat();
        let dt = 1.0 / 60.0;
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        // A right punch faded in, between its markers 0 and 1 (frames 8
        // and 11).
        assert!(attack(&mut b, false, true));
        for _ in 0..17 {
            fight_advance(&mut b, dt);
        }
        let before = b.fight.expect("punching");
        assert!(before.hitting() && before.weight() == 1.0, "{before:?}");
        // The layer stops over 0.33 s: no longer layer 1's, it plays on from
        // where it stood, fading out.
        fade_layer1(&mut b, 0.33);
        let f = b.fight.expect("fading");
        assert!(!f.on_layer() && f.out == Some((1.0, 0.33)) && f.weight() == 1.0, "{f:?}");
        // Faded on over a shorter stop: the shorter time left.
        fade_layer1(&mut b, 0.1);
        assert_eq!(b.fight.and_then(|f| f.out), Some((1.0, 0.1)));
        fight_advance(&mut b, dt);
        let f = b.fight.expect("fading");
        assert!(f.time > before.time && f.weight() < 1.0, "{f:?}");
        // Not a punch to `rider_attack`: one starts at once, the faded one
        // beneath it from its weight, over what it had left.
        let (time, (w, left)) = (f.time, f.out.unwrap());
        assert!(attack(&mut b, true, false));
        let f = b.fight.expect("punching again");
        assert!(f.anim == 0x144 && f.on_layer(), "{f:?}");
        let o = f.faded[0].expect("beneath");
        assert!(o.anim == 0x143 && o.time == time && o.weight == w && o.left == left, "{o:?}");
        // Faded out alone, it goes.
        let mut b = Board::spawn(&world, Vec3::ZERO, Vec3::X);
        attack(&mut b, false, true);
        fight_advance(&mut b, dt);
        fade_layer1(&mut b, 0.1);
        for _ in 0..7 {
            fight_advance(&mut b, dt);
        }
        assert!(b.fight.is_none(), "{:?}", b.fight);
    }

    fn w_flat() -> crate::collide::CollisionWorld {
        let h = 100_000.0;
        let mut b = crate::collide::Builder::default();
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(2000.0)
    }

    #[test]
    fn a_hard_knock_crashes_and_a_soft_one_wobbles() {
        let w = {
            let h = 100_000.0;
            let mut b = crate::collide::Builder::default();
            b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
            b.build(2000.0)
        };
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        b.vel = Vec3::X * 1000.0;
        // Crouching (the jump held a tick): the wobble ends the crouch.
        b.charge = 1.0 / 60.0;
        assert!(!knock(&mut b, 300.0, Vec3::Y, Some(1), &mut Rand::default()));
        assert!(b.anim.wobble.is_some() && b.crash.is_none());
        assert_eq!(b.charge, 0.0);
        assert!(b.outbox.puffs.is_empty());
        let mut b = Board::spawn(&w, Vec3::ZERO, Vec3::X);
        let at = b.pos;
        assert!(knock_took(&mut b, 900.0, Vec3::Y, Some(1), 80.0, &mut Rand::default()) == Some(true));
        assert!(b.crash.is_some());
        // The crash asks a snow puff of the impulse held to 555.6, the
        // knock's direction × the riders' distance past the root.
        let p = b.outbox.puffs[0];
        assert_eq!((p.strength, p.normal), (555.55554, Vec3::Y));
        assert!((p.place - (at + Vec3::Y * 80.0)).length() < 1e-3);
    }

    #[test]
    fn a_body_from_another_machine_bumps_as_a_rider_here_would() {
        let w = {
            let h = 100_000.0;
            let mut b = crate::collide::Builder::default();
            b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
            b.build(2000.0)
        };
        let pair = || {
            let mut a = Board::spawn(&w, Vec3::ZERO, Vec3::X);
            let mut b = Board::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::X);
            (a.vel, b.vel) = (Vec3::X * 1000.0, Vec3::new(1000.0, -600.0, 0.0));
            (a, b)
        };
        // The game's contact between two riders here.
        let (mut a, mut b) = pair();
        let mut cool = 0;
        let knocks = contact(Pair { a: &mut a, b: &mut b, ia: 0, ib: 1, cool: &mut cool, distance: 50.0 }, &mut Rand::default());
        assert!(!knocks.is_empty());
        let (a_vel, b_vel) = (a.vel, b.vel);
        // The same with `b` on another machine: our rider gets the same
        // knock, and the knock sent makes `b`'s the same over there.
        let (mut a, mut b) = pair();
        let mut cool = 0;
        let hit = contact_body(&mut a, &Body::of(&b), &mut cool, &mut Rand::default()).unwrap();
        assert_eq!((hit.ours, a.vel), (Some(false), a_vel));
        let (impulse, dir) = hit.theirs.unwrap();
        assert_eq!(take_knock(&mut b, impulse, dir, false, &mut Rand::default()), Some(false));
        assert_eq!(b.vel, b_vel);
        // Then the cooldown: pushed apart only.
        assert_eq!(contact_body(&mut a, &Body::of(&b).carried(-Vec3::Y * 30.0), &mut cool, &mut Rand::default()).map(|h| h.theirs), Some(None));
        // Far apart: nothing.
        assert!(contact_body(&mut a, &Body::of(&b).carried(Vec3::Y * 1000.0), &mut 0, &mut Rand::default()).is_none());
    }
}
