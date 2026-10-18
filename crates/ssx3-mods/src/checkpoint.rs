//! The `checkpoint` mod (`docs/mods.md`): a respawn point to retry a line.
//! The player sets it where the rider rides, and returns to it later: the
//! rider's state as it was there (the board: place, frame, velocity, the
//! riding state, the stance; its animation; the meters) put back behind the
//! game's own reset (its fade, its placing, the camera snapped behind), the
//! race's clock and score untouched. This is the plain part: which states
//! may be kept ([`can_set`]), what is kept ([`store`]) and how it goes
//! back ([`hold`], [`put_back`]); `ssx3-game`'s `mods/checkpoint.rs` reads
//! the buttons, holds the slots and acts at the race's step.

use glam::Vec3;
use ssx3_rider::anim::Anim;
use ssx3_rider::board::Board;
use ssx3_rider::trick::Tricks;

use crate::{Mod, ModOption, OptionKind, Options};

/// The speed choices' names, in the option's order.
pub const SPEEDS: [&str; 3] = ["keep", "rest", "set"];

/// The mod's options.
pub const OPTIONS: [ModOption; 6] = [
    ModOption {
        key: "slots",
        label: "Slots",
        about: "How many checkpoints you keep at once; Select + Left/Right (or \\) picks the one set and returned to.",
        unit: "",
        kind: OptionKind::Range { min: 1.0, max: 3.0, step: 1.0 },
        default: 1.0,
    },
    ModOption {
        key: "speed",
        label: "Speed back",
        about: "Back at the checkpoint: keep the speed you had there, set off at rest, or at the speed below.",
        unit: "",
        kind: OptionKind::Named(&SPEEDS),
        default: 0.0,
    },
    ModOption {
        key: "set_speed",
        label: "Set speed",
        about: "With Speed back on set: the speed you set off at, along the way you were going.",
        unit: "km/h",
        kind: OptionKind::Range { min: 0.0, max: 150.0, step: 5.0 },
        default: 40.0,
    },
    ModOption {
        key: "in_air",
        label: "Set in the air",
        about: "A checkpoint may be set in the air (not mid-trick), not only riding on the snow.",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
    ModOption {
        key: "meters",
        label: "Restore meters",
        about: "Back at the checkpoint the boost and trick meters are as they were there; off keeps the ones you have.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
    ModOption {
        key: "in_events",
        label: "In events",
        about: "Checkpoints in races and events too, not only in free ride (never in an online race).",
        unit: "",
        kind: OptionKind::Switch,
        default: 0.0,
    },
];

/// The speed the rider sets off at from a checkpoint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Speed {
    /// The velocity it had there.
    Keep,
    /// None.
    Rest,
    /// This speed (cm/s) along the velocity it had there (its heading if
    /// it had none).
    Set(f32),
}

/// The mod as the run's options ask for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub slots: usize,
    pub speed: Speed,
    pub in_air: bool,
    pub meters: bool,
    pub in_events: bool,
}

/// km/h as cm/s.
const KMH: f32 = 100_000.0 / 3600.0;

impl Settings {
    pub fn of(options: &Options) -> Settings {
        let get = |k| options.get(Mod::Checkpoint, k);
        let speed = match get("speed") as usize {
            1 => Speed::Rest,
            2 => Speed::Set(get("set_speed") * KMH),
            _ => Speed::Keep,
        };
        Settings { slots: (get("slots").round() as usize).clamp(1, 3), speed, in_air: get("in_air") != 0.0, meters: get("meters") != 0.0, in_events: get("in_events") != 0.0 }
    }
}

/// Why a checkpoint can't be set now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Past the finish.
    Finished,
    /// Being put back on the path (state 9).
    Resetting,
    /// Crashed, tumbling or without the board.
    Crashed,
    /// On a rail, in a stall, a press, a fight or at the gate.
    Busy,
    /// Off the snow (without `in_air`).
    InAir,
    /// A trick under way in the air (a grab, a spin or a flip).
    Trick,
}

impl Refusal {
    /// The note shown for it.
    pub fn note(self) -> &'static str {
        match self {
            Refusal::Finished => "No checkpoint past the finish",
            Refusal::Resetting => "No checkpoint while resetting",
            Refusal::Crashed => "No checkpoint while crashed",
            Refusal::Busy => "No checkpoint on a rail or mid-trick",
            Refusal::InAir => "No checkpoint in the air",
            Refusal::Trick => "No checkpoint mid-trick",
        }
    }
}

/// Whether a checkpoint may be set with the rider as it is: riding, not
/// crashed or resetting, not on a rail or mid-trick; on the snow, or in the
/// air without a trick under way with `in_air`.
pub fn can_set(board: &Board, tricks: &Tricks, s: &Settings) -> Result<(), Refusal> {
    if board.finished || board.finish.is_some() || board.finish_pending() {
        return Err(Refusal::Finished);
    }
    if board.reset.is_some() {
        return Err(Refusal::Resetting);
    }
    if board.crash.is_some() || board.lost_board.is_some() || board.fall.falling {
        return Err(Refusal::Crashed);
    }
    if board.rail.is_some() || board.stall.is_some() || board.fight.is_some() || board.gate.is_some() || board.press != 0 || tricks.press.is_some() || tricks.uber_grind.is_some() {
        return Err(Refusal::Busy);
    }
    if !board.grounded {
        if !s.in_air {
            return Err(Refusal::InAir);
        }
        if tricks.held.is_some() || tricks.air_anim.is_some() || tricks.spin != 0.0 || tricks.flip != 0.0 {
            return Err(Refusal::Trick);
        }
    }
    Ok(())
}

/// The boost meter and the trick level (the Uber meter) with its timer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meters {
    pub meter: f32,
    pub level: u8,
    pub level_timer: f32,
}

impl Meters {
    pub fn of(t: &Tricks) -> Meters {
        Meters { meter: t.meter, level: t.level, level_timer: t.level_timer }
    }

    pub fn put(self, t: &mut Tricks) {
        (t.meter, t.level, t.level_timer) = (self.meter, self.level, self.level_timer);
    }
}

/// A checkpoint: the rider as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub board: Board,
    pub anim: Anim,
    pub meters: Meters,
}

/// The rider kept as it is now.
pub fn store(board: &Board, anim: &Anim, tricks: &Tricks) -> Saved {
    Saved { board: board.clone(), anim: anim.clone(), meters: Meters::of(tricks) }
}

/// `saved` as the board now: what the rider was there, but what belongs to
/// the run kept from `now` (who rides it and how it is set up, the tick
/// count, the finish, what this tick asks of the world), the steps it
/// noted (left the ground, came on to it) moved on by the ticks since, and
/// `coyote-time`'s notes dropped.
fn restored(saved: &Board, now: &Board) -> Board {
    let mut b = saved.clone();
    let since = now.ticks - saved.ticks;
    (b.character, b.stats, b.human, b.index, b.outfit_size, b.no_knockdowns, b.recover_difficulty) = (now.character, now.stats,now.human, now.index, now.outfit_size, now.no_knockdowns, now.recover_difficulty);
    (b.magnet, b.coyote, b.time_scale, b.ticks) = (now.magnet, now.coyote, now.time_scale, now.ticks);
    (b.finished, b.finish) = (now.finished, now.finish);
    b.outbox = now.outbox.clone();
    b.coyote_state = Default::default();
    if b.ground_mode.left_ground != -1 {
        b.ground_mode.left_ground += since;
    }
    b.ground_mode.touched += since;
    b
}

/// While the game's reset holds the rider (state 9, after its placing):
/// the board at the checkpoint, still in that state, so it waits there
/// behind the fade as the game's reset waits on the path.
pub fn hold(saved: &Saved, board: &mut Board, anim: &mut Anim) {
    let reset = board.reset;
    *board = restored(&saved.board, board);
    board.reset = reset;
    *anim = saved.anim.clone();
}

/// The rider back at the checkpoint, riding on: the board as it was there
/// at the speed `s` asks for, its animation, the trick sequence under way
/// ended unpaid (as a teleport ends it: the score untouched), and the
/// meters as they were there with `meters`, else `now` (what they were as
/// the return was asked for, before the reset's share).
pub fn put_back(saved: &Saved, s: &Settings, now: Meters, board: &mut Board, anim: &mut Anim, tricks: &mut Tricks) {
    *board = restored(&saved.board, board);
    let v = saved.board.vel;
    board.vel = match s.speed {
        Speed::Keep => v,
        Speed::Rest => Vec3::ZERO,
        Speed::Set(speed) => v.try_normalize().unwrap_or(saved.board.heading) * speed,
    };
    *anim = saved.anim.clone();
    tricks.teleported();
    tricks.rotation.clear_shares();
    tricks.prewind = Default::default();
    (tricks.spin, tricks.flip) = (0.0, 0.0);
    if s.meters { saved.meters } else { now }.put(tricks);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModSet;

    fn riding() -> (Board, Anim, Tricks) {
        let mut b = Board::fresh(Vec3::new(100.0, -2000.0, 350.0), Vec3::new(0.0, -1.0, 0.0));
        (b.grounded, b.vel, b.switch, b.ticks) = (true, Vec3::new(30.0, -1200.0, -40.0), true, 500);
        b.ground_mode.left_ground = 420;
        b.ground_mode.touched = 470;
        let mut t = Tricks::default();
        (t.meter, t.level, t.level_timer, t.score) = (0.6, 2, 1.5, 12_000);
        (b, Anim::default(), t)
    }

    #[test]
    fn off_is_the_game_and_the_defaults() {
        let o = Options::default();
        assert!(!ModSet::default().on(Mod::Checkpoint));
        assert_eq!(ModSet::default().tuning(&o), ssx3_rider::board::Tuning::default());
        assert_eq!(Settings::of(&o), Settings { slots: 1, speed: Speed::Keep, in_air: false, meters: true, in_events: false });
        let mut o = Options::default();
        o.set(Mod::Checkpoint, "speed", 2.0).unwrap();
        o.set(Mod::Checkpoint, "set_speed", 36.0).unwrap();
        o.set(Mod::Checkpoint, "slots", 3.0).unwrap();
        let s = Settings::of(&o);
        assert_eq!(s.slots, 3);
        let Speed::Set(v) = s.speed else { panic!("{:?}", s.speed) };
        assert!((v - 1000.0).abs() < 0.01, "{v}");
    }

    /// Stored and put back at once, the rider is what it was.
    #[test]
    fn store_then_put_back_is_the_same_rider() {
        let (b, a, t) = riding();
        let s = Settings::of(&Options::default());
        let saved = store(&b, &a, &t);
        let (mut b2, mut a2, mut t2) = (b.clone(), a.clone(), t.clone());
        put_back(&saved, &s, Meters::of(&t), &mut b2, &mut a2, &mut t2);
        assert_eq!(b2, b);
        assert_eq!(a2, a);
        assert_eq!((Meters::of(&t2), t2.score), (Meters::of(&t), t.score));
    }

    /// Later, elsewhere: the place, frame, velocity, stance and meters are
    /// the checkpoint's; the tick count, the score and the run's own fields
    /// stay; the steps noted move on with the ticks.
    #[test]
    fn put_back_later_returns_the_place_not_the_run() {
        let (b, a, t) = riding();
        let saved = store(&b, &a, &t);
        let (mut now, mut an, mut tn) = (b.clone(), a.clone(), t.clone());
        (now.pos, now.vel, now.heading, now.switch, now.grounded, now.ticks) = (Vec3::new(9000.0, -40_000.0, -3000.0), Vec3::new(500.0, -2500.0, -900.0), Vec3::X, false, false, 800);
        now.boosts.speed_boost = 2.0;
        (tn.meter, tn.level, tn.score) = (0.1, 0, 30_000);
        let at_press = Meters::of(&tn);
        let mut s = Settings::of(&Options::default());
        put_back(&saved, &s, at_press, &mut now, &mut an, &mut tn);
        assert_eq!((now.pos, now.vel, now.heading, now.switch, now.grounded), (b.pos, b.vel, b.heading, b.switch, true));
        assert_eq!(now.boosts, b.boosts);
        assert_eq!((now.ticks, now.ground_mode.left_ground, now.ground_mode.touched), (800, 720, 770));
        assert_eq!((Meters::of(&tn), tn.score), (saved.meters, 30_000));
        // The meters kept, at rest, at a set speed.
        s.meters = false;
        s.speed = Speed::Rest;
        put_back(&saved, &s, at_press, &mut now, &mut an, &mut tn);
        assert_eq!((Meters::of(&tn), now.vel), (at_press, Vec3::ZERO));
        s.speed = Speed::Set(500.0);
        put_back(&saved, &s, at_press, &mut now, &mut an, &mut tn);
        assert!((now.vel.length() - 500.0).abs() < 0.01 && now.vel.dot(b.vel) > 0.0);
    }

    /// Held by the reset: the checkpoint's place, still resetting.
    #[test]
    fn hold_keeps_the_reset() {
        let (b, a, t) = riding();
        let saved = store(&b, &a, &t);
        let mut now = b.clone();
        now.pos = Vec3::new(1.0, 2.0, 3.0);
        now.reset_from_input();
        let mut an = a.clone();
        hold(&saved, &mut now, &mut an);
        assert_eq!(now.pos, b.pos);
        assert!(now.reset.is_some());
    }

    #[test]
    fn refused_states() {
        let (b, _, t) = riding();
        let mut s = Settings::of(&Options::default());
        assert_eq!(can_set(&b, &t, &s), Ok(()));
        let with = |f: &dyn Fn(&mut Board)| {
            let mut x = b.clone();
            f(&mut x);
            x
        };
        assert_eq!(can_set(&with(&|x| x.finished = true), &t, &s), Err(Refusal::Finished));
        assert_eq!(can_set(&with(&|x| x.reset_from_input()), &t, &s), Err(Refusal::Resetting));
        assert_eq!(can_set(&with(&|x| x.fall.falling = true), &t, &s), Err(Refusal::Crashed));
        assert_eq!(can_set(&with(&|x| x.press = 1), &t, &s), Err(Refusal::Busy));
        let air = with(&|x| x.grounded = false);
        assert_eq!(can_set(&air, &t, &s), Err(Refusal::InAir));
        s.in_air = true;
        assert_eq!(can_set(&air, &t, &s), Ok(()));
        let mut spinning = t.clone();
        spinning.spin = 180.0;
        assert_eq!(can_set(&air, &spinning, &s), Err(Refusal::Trick));
    }
}
