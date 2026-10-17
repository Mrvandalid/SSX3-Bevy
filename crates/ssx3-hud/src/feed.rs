//! The HUD's message slots on the human player's trick object
//! (`trick+0x1B0`: 0x2C slots of 0x9C bytes, `docs/code/ui.md`, *The trick
//! messages*), and what fills them each tick (`trick_hud_tick`,
//! `0x117FE0`). The riding code posts the rest (`trick_message`,
//! `0x117B88`, from the combo's end, the milestones, the landing, the
//! bank, the recover bonus, the resets): the game crate passes its posts
//! on here ([`Feed::message`], [`Feed::hold`], [`Feed::clear`]). Only the
//! human player's trick object has the slots (`trick_attach`, `0x1172E0`),
//! so the AI's posts go nowhere.
//!
//! Ids below 0x22 have a slot of their own (its index); the others share
//! slots 0x23–0x2B ([`Feed::slot_for`]). Some ids the feed keeps up are
//! never drawn (the dial 0xC, 0xD and 0x10–0x17, the modifier's worth 0xF,
//! the money 0x19, which only free ride shows): they hold own slots, so
//! leaving them out changes nothing on screen.

/// The message ids (`docs/code/ui.md`, *Trick messages drawn*).
pub mod id {
    /// The trick's name.
    pub const NAME: u8 = 0;
    /// The jump's points so far, with its rating's stars.
    pub const POINTS: u8 = 1;
    /// The bonuses (milestones and modifiers), "+%s".
    pub const BONUS: u8 = 2;
    /// The combo under way.
    pub const COMBO: u8 = 3;
    /// The multiplier, "X%s".
    pub const MULTIPLIER: u8 = 4;
    /// The meter's stem and coil.
    pub const STEM: u8 = 5;
    pub const COIL: u8 = 6;
    /// The run's score.
    pub const SCORE: u8 = 7;
    /// The trick level's letters, and its timer.
    pub const LEVEL: u8 = 8;
    pub const LEVEL_TIMER: u8 = 9;
    /// The letters the Ubers under way would light.
    pub const LETTERS: u8 = 10;
    /// The crash's recover meter.
    pub const RECOVER: u8 = 0xB;
    /// The trick modifier's word ("STALLED!" …).
    pub const MODIFIER: u8 = 0xE;
    /// The points' pop (the meter's width and the score's colour).
    pub const POP: u8 = 0x18;
    /// The character's money, held each tick (drawn in free ride: flag
    /// 0x100).
    pub const MONEY: u8 = 0x19;
    /// A mission started (1 s: GO) and done (1.5 s, its money as its
    /// points: MISSION SUCCESS).
    pub const MISSION_STARTED: u8 = 0x1A;
    pub const MISSION_DONE: u8 = 0x1B;
    /// The milestones: big air, long rail, long press, long plant, long grab.
    pub const BIG_AIR: u8 = 0x1C;
    pub const LONG_GRAB: u8 = 0x20;
    pub const RECOVERED: u8 = 0x21;
    /// A landed jump's points (0x24 a repeat's).
    pub const LANDED: u8 = 0x23;
    pub const LANDED_REPEAT: u8 = 0x24;
    /// The sequence's points banked, the combo's end, the combo's pot and
    /// the bonuses banked.
    pub const BANKED: u8 = 0x25;
    pub const COMBO_END: u8 = 0x26;
    pub const BANKED_COMBO: u8 = 0x27;
    pub const BANKED_BONUS: u8 = 0x28;
    /// A checkpoint passed (`trick_checkpoint`, slope style), a time
    /// challenge's split at a station (seconds over it) and a points
    /// challenge's (points over it).
    pub const CHECKPOINT: u8 = 0x29;
    pub const SPLIT_TIME: u8 = 0x2A;
    pub const SPLIT_POINTS: u8 = 0x2B;
    /// Another rider punched down (`knkd`), a named combination (`monster
    /// trick`), a reset off the course (`Off Limits`).
    pub const KNOCKDOWN: u8 = 0x2C;
    /// A collectable's money, "Collect +%s" (`trick_reward` kind 3).
    pub const COLLECT: u8 = 0x31;
    /// Money a script's points (`trick_reward` kind 1), a sequence (0) and
    /// a combo (2) earned in free ride, flying to the money (flag 0x200).
    pub const MONEY_POINTS: u8 = 0x2E;
    pub const MONEY_SEQUENCE: u8 = 0x2F;
    pub const MONEY_COMBO: u8 = 0x30;
    pub const NAMED_COMBO: u8 = 0x32;
    pub const WRONG_WAY: u8 = 0x33;
}

/// The slots (`trick_attach`: 0x2C of them).
pub const SLOTS: usize = 0x2C;
/// Ids below this have their own slot; the others share from [`SHARED`].
const OWN: u8 = 0x22;
const SHARED: usize = 0x23;

/// The modifiers' words by kind − 1 (`0x457420`…, `trick_hud_tick`).
pub const MODIFIERS: [&str; 5] = ["STALLED!", "OFF-AXIS!", "INVERTED!", "LATE SPIN!", "LATE FLIP!"];

/// `0x117FE0`'s steps (`0x49B000`…): how far a gauge moves a tick.
const METER_STEP: f32 = 0.016666668;
const LEVEL_SHARE: f32 = 0.11111111;
const LEVEL_STEP: f32 = 0.0066666673;
const LETTER_SHARE: f32 = 0.11111111;
const LETTER_STEP: f32 = 0.016666668;
const TIMER_SHARE: f32 = 0.05;
const TIMER_STEP: f32 = 0.016666668;
/// The combo's, the bonus's and the multiplier's settling (`0x49B020`…):
/// above 1.0166667 down a sixtieth, below 0.98333335 up, else 1.
const SETTLE: [f32; 3] = [1.0166667, 0.016666668, 0.98333335];
/// The combo's shown pot counts toward the pot by 70 a tick.
const COUNT_STEP: i32 = 70;
/// The combo timer's quarters (`0x49B02C`): (int)(timer × 3.2666669).
const QUARTERS: f32 = 3.266_667;
/// The name's time on screen (`0x118FF8`: 3 s).
const NAME_TIME: f32 = 3.0;
/// The slots' clock (`0x116FB8`: 1/60 a tick, `gp−0x7B18`).
const TICK: f32 = 0.016666668;

/// One slot (`+0x00` the id, 0x34 for none: here `None`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slot {
    pub id: u8,
    /// `+0x08`, `+0x04`: the time shown and the duration; a held slot has
    /// −1 and keeps its progress as −time.
    pub time: f32,
    pub duration: f32,
    /// `+0x0C`, `+0x10` and `+0x14`: a value, the combo's timer in
    /// quarters, and the points.
    pub value: i32,
    pub quarter: i32,
    pub points: i32,
    /// `+0x18`: "%d" of the points, or a word.
    pub text: String,
}

impl Slot {
    /// time / duration: how far along it is (a held slot's set value).
    pub fn progress(&self) -> f32 {
        self.time / self.duration
    }
}

/// What the rider was doing as `trick_hud_tick` reads it (`rider_state`).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum State {
    /// Crouching for a jump (2): the modifier's word stays as it was.
    Crouch,
    /// In the air state (5).
    Air(Air),
    /// Down (8): the recover meter (the crash state's `+0x70`), and getting
    /// up (its phase 3), when the meter isn't shown.
    Crash { recover: f32, getting_up: bool },
    #[default]
    Other,
}

/// The air state's part: whether the rotation has turned on either axis
/// (`air_rotation_dir`, `0x135F70`), whether the D-pad is held
/// (`air_dpad_dir`, `0x1360C8`), and the modifier they make, by kind
/// (1–5, [`MODIFIERS`]) with its worth.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Air {
    pub turning: bool,
    pub dpad: bool,
    pub modifier: Option<(u8, u32)>,
}

/// What `trick_hud_tick` reads of the rider and its tricks.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Rider {
    /// The boost meter (`Rider+0x2F8`, 0 to 1).
    pub meter: f32,
    /// The jump's points so far / 10,000 (`trick+0x14`), which the meter gains
    /// at a clean landing.
    pub pending: f32,
    /// The meter's drain mode (`Rider+0x304`): with 3 the pending share isn't shown.
    pub drain_mode: u8,
    /// The trick level (`Rider+0x2F4`) and its timer (`+0x2F0`, s).
    pub level: u8,
    pub level_timer: f32,
    /// The run score (`trick+0x198`).
    pub score: i32,
    /// The jump's points so far as the game rounds them (`0x117948`), its
    /// bonus (`trick+0x1C`, `0x117908`) and milestones (`+0x84`).
    pub points: i32,
    pub bonus: i32,
    pub milestones: i32,
    /// The combo: tricks in it (`+0x9C`), its pot (`+0xA0`) and its timer
    /// (`+0xA4`, negative for none).
    pub combo: (i32, i32, f32),
    /// The Ubers ended this sequence (`+0x54`) and one under way (`+0x5C`).
    pub ubers: i32,
    pub uber: bool,
    pub state: State,
    /// The character's money (`econ_money_rider`, the Econ interface's 11).
    pub money: i32,
}

/// The slots.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Feed {
    pub slots: Vec<Option<Slot>>,
}

impl Default for Feed {
    fn default() -> Self {
        Feed { slots: vec![None; SLOTS] }
    }
}

/// The gauges' easing: toward `target`, at most `step` from `prev`.
fn ease(target: f32, prev: f32, step: f32) -> f32 {
    if target + step < prev {
        prev - step
    } else if prev < target - step {
        prev + step
    } else {
        target
    }
}

/// Message 9, the trick level's timer, through a tick of `trick_hud_tick`
/// (`0x117FE0`): idle, it starts when the timer runs (the level's sound and
/// announcer, `sound_trick_level`); showing, it ends once its progress has
/// come to 1 with the timer at 0 (the level lost, `sound_level_lost`), else
/// its progress eases toward 1 − the timer × 0.05, a sixtieth a tick.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LevelTimer {
    Idle,
    Started,
    Held(f32),
    Ended,
}

impl LevelTimer {
    /// The step from the message's progress (`None`: idle) and the timer (s).
    pub fn step(prev: Option<f32>, timer: f32) -> LevelTimer {
        match prev {
            None if timer > 0.0 => LevelTimer::Started,
            None => LevelTimer::Idle,
            Some(p) if p == 1.0 && timer == 0.0 => LevelTimer::Ended,
            Some(p) => LevelTimer::Held(ease(1.0 - timer * TIMER_SHARE, p, TIMER_STEP)),
        }
    }

    /// The progress it leaves (`None`: idle).
    pub fn progress(self) -> Option<f32> {
        match self {
            LevelTimer::Idle | LevelTimer::Ended => None,
            LevelTimer::Started => Some(0.0),
            LevelTimer::Held(p) => Some(p),
        }
    }
}

/// Message 6's progress, the meter's gauge (`trick_hud_tick`): the meter
/// at first, then eased toward it. `meter_sounds_tick` hears its tenths.
pub fn coil_step(prev: Option<f32>, meter: f32) -> f32 {
    match prev {
        None => meter,
        Some(prev) => ease(meter, prev, METER_STEP),
    }
}

/// The combo's, the bonus's and the multiplier's progress, settling on 1.
fn settle(p: f32) -> f32 {
    if SETTLE[0] < p {
        p - SETTLE[1]
    } else if p < SETTLE[2] {
        p + SETTLE[1]
    } else {
        1.0
    }
}

/// `trick_rating` (`0x119310`): the points' stars (under 1,000 none, then
/// one each at 1,000, 2,500, 4,000, 7,500 and 11,500).
pub fn rating(points: i32) -> i32 {
    [1000, 2500, 4000, 7500, 11500].iter().take_while(|&&t| points >= t).count() as i32
}

impl Feed {
    /// The slot an id has its own (ids below 0x22).
    pub fn get(&self, id: u8) -> Option<&Slot> {
        if id < OWN { self.slots.get(usize::from(id)).and_then(Option::as_ref) } else { self.slots[SHARED..].iter().flatten().find(|s| s.id == id) }
    }

    /// `trickmsg_active` (`0x117400`): a slot shows `id`. (The game builds a
    /// set of the ids at the first ask after the tick; the HUD's update, the
    /// only one asking, comes after every post.)
    pub fn active(&self, id: u8) -> bool {
        self.slots.iter().flatten().any(|s| s.id == id)
    }

    /// `trickmsg_slot` (`0x117A58`): an id below 0x22 its own; another the
    /// first free shared slot, or the one least far along (none at or past
    /// its end).
    pub fn slot_for(&self, id: u8) -> Option<usize> {
        if id < OWN {
            return Some(usize::from(id));
        }
        let mut best = (1.0f32, None);
        for k in SHARED..self.slots.len() {
            let Some(s) = &self.slots[k] else { return Some(k) };
            let p = s.progress();
            if p < best.0 {
                best = (p, Some(k));
            }
        }
        best.1
    }

    /// `trick_message` (`0x117B88`, `trickmsg_fill` `0x1170A8`): `id` for
    /// `duration` seconds (−1 held), its points also as its text ("%d").
    pub fn message(&mut self, id: u8, duration: f32, points: i32, value: i32) {
        if let Some(k) = self.slot_for(id) {
            let quarter = self.slots[k].as_ref().map_or(0, |s| s.quarter);
            self.slots[k] = Some(Slot { id, time: 0.0, duration, value, quarter, points, text: points.to_string() });
        }
    }

    /// `0x117AE8` (`0x117048`): a message with a word for its text.
    pub fn message_text(&mut self, id: u8, text: &str, value: i32, duration: f32) {
        if let Some(k) = self.slot_for(id) {
            let quarter = self.slots[k].as_ref().map_or(0, |s| s.quarter);
            self.slots[k] = Some(Slot { id, time: 0.0, duration, value, quarter, points: 0, text: text.to_string() });
        }
    }

    /// `trickmsg_hold` (`0x1171A8`) on an id's own slot: held (duration −1)
    /// with its progress set to `p`.
    pub fn hold(&mut self, id: u8, p: f32, points: i32, value: i32) {
        let k = usize::from(id);
        let quarter = self.slots[k].as_ref().map_or(0, |s| s.quarter);
        self.slots[k] = Some(Slot { id, time: -p, duration: -1.0, value, quarter, points, text: points.to_string() });
    }

    /// `trick_combo_add`'s hold (`0x117638`): the combo restarts its pop,
    /// counting on from the pot it shows (0 when not showing).
    pub fn hold_keeping_points(&mut self, id: u8, p: f32, value: i32) {
        let points = self.get(id).map_or(0, |s| s.points);
        self.hold(id, p, points, value);
    }

    /// The clear (`0x1179E0`): an id's own slot, or every shared slot
    /// showing it.
    pub fn clear(&mut self, id: u8) {
        if id < OWN {
            self.slots[usize::from(id)] = None;
        } else {
            for s in &mut self.slots[SHARED..] {
                if s.as_ref().is_some_and(|s| s.id == id) {
                    *s = None;
                }
            }
        }
    }

    fn progress(&self, id: u8) -> Option<f32> {
        self.get(id).map(Slot::progress)
    }

    /// The slots' clock (`0x116FB8`, each slot at the end of `trick_tick`):
    /// each timed slot on by a tick, gone at its duration.
    pub fn tick_timers(&mut self) {
        for s in self.slots.iter_mut() {
            if let Some(slot) = s
                && slot.duration != -1.0
            {
                slot.time += TICK;
                if slot.duration <= slot.time {
                    *s = None;
                }
            }
        }
    }

    /// `trick_name_message` (`0x118FF8`): the trick's name, for 3 s, its
    /// value whether the trick was a repeat.
    pub fn post_name(&mut self, name: &str, repeat: bool) {
        self.message_text(id::NAME, name, i32::from(repeat), NAME_TIME);
    }

    /// The end of `trick_tick` (`0x117C28`): `trick_hud_tick` (`0x117FE0`),
    /// then the slots' clock.
    pub fn tick(&mut self, r: &Rider) {
        self.hud_tick(r);
        self.tick_timers();
    }

    /// `trick_hud_tick` (`0x117FE0`), less the modifiers' scoring (the
    /// riding code's) and what's never drawn.
    fn hud_tick(&mut self, r: &Rider) {
        // 1: the jump's points so far, held, with their stars.
        if r.points > 0 {
            self.message(id::POINTS, -1.0, r.points, rating(r.points));
        }
        // 0xB: down, the recover meter, unless getting up.
        match r.state {
            State::Crash { recover, getting_up: false } => self.hold(id::RECOVER, recover.min(1.0), 0, 0),
            _ => self.clear(id::RECOVER),
        }
        // 0xE: in the air, the modifier the D-pad makes against the
        // rotation; when it changes, the bonus's message pops again. Let go,
        // the word stays; crouching too; otherwise it goes.
        match r.state {
            State::Crouch => {}
            State::Air(a) if a.turning => {
                if a.dpad {
                    match a.modifier {
                        Some((kind, _)) => {
                            let shown = self.get(id::MODIFIER).map_or(0, |s| s.value);
                            self.message_text(id::MODIFIER, MODIFIERS[usize::from(kind - 1)], i32::from(kind), -1.0);
                            if i32::from(kind) != shown {
                                self.hold(id::BONUS, 0.0, r.milestones + r.bonus, r.bonus);
                            }
                        }
                        None => self.clear(id::MODIFIER),
                    }
                }
            }
            _ => self.clear(id::MODIFIER),
        }
        // 5: the meter with the jump's points still to come, 6: the meter.
        let stem = match self.progress(id::STEM) {
            None => r.meter,
            Some(prev) => ease((r.meter + if r.drain_mode == 3 { 0.0 } else { r.pending }).min(1.0), prev, METER_STEP),
        };
        let coil = coil_step(self.progress(id::COIL), r.meter);
        self.hold(id::STEM, stem, 0, 0);
        self.hold(id::COIL, coil, 0, 0);
        // 8: the trick level, a ninth of the gauge per level above 1.
        if r.level == 0 {
            self.clear(id::LEVEL);
        } else {
            if self.get(id::LEVEL).is_none() {
                self.hold(id::LEVEL, 0.0, 0, 0);
            }
            let level = i32::from(r.level.min(10));
            let target = ((level - 1) as f32 * LEVEL_SHARE).min(1.0);
            let p = ease(target, self.progress(id::LEVEL).unwrap_or(0.0), LEVEL_STEP);
            self.hold(id::LEVEL, p, 0, level - 1);
        }
        // 10: the letters the Ubers of this sequence (and one under way)
        // would add, as many as the level leaves.
        let room = 10 - i32::from(r.level.min(10));
        if (!r.uber && r.ubers == 0) || room < 1 {
            self.clear(id::LETTERS);
        } else {
            let n = (r.ubers + i32::from(r.uber)).min(room);
            if self.get(id::LETTERS).is_none() {
                self.hold(id::LETTERS, 0.0, 0, 0);
            }
            let p = ease((n as f32 * LETTER_SHARE).min(1.0), self.progress(id::LETTERS).unwrap_or(0.0), LETTER_STEP);
            self.hold(id::LETTERS, p, 0, n);
        }
        // 9: the level's timer, 20 s to the gauge.
        match LevelTimer::step(self.progress(id::LEVEL_TIMER), r.level_timer) {
            LevelTimer::Idle => {}
            LevelTimer::Started => self.hold(id::LEVEL_TIMER, 0.0, 0, 0),
            LevelTimer::Ended => self.clear(id::LEVEL_TIMER),
            LevelTimer::Held(p) => self.hold(id::LEVEL_TIMER, p, 0, i32::from(r.level.min(11))),
        }
        // 7: the score.
        self.hold(id::SCORE, 0.0, r.score, 0);
        // 3: the combo, while showing: its pot counted up by 70 a tick, its
        // pop settling, the timer in quarters (4 with none).
        if let Some(s) = self.get(id::COMBO) {
            let (shown, pot) = (s.points, r.combo.1);
            let points = if shown > pot + COUNT_STEP {
                shown - COUNT_STEP
            } else if shown < pot - COUNT_STEP {
                shown + COUNT_STEP
            } else {
                pot
            };
            let p = settle(s.progress());
            self.hold(id::COMBO, p, points, r.combo.0);
            let quarter = if r.combo.2 < 0.0 { 4 } else { (r.combo.2 * QUARTERS) as i32 };
            if let Some(s) = &mut self.slots[usize::from(id::COMBO)] {
                s.quarter = quarter;
            }
        }
        // 2: the bonuses: shown once there are any, popping again when the
        // milestones change.
        let total = r.milestones + r.bonus;
        match self.get(id::BONUS) {
            None => {
                if total > 0 {
                    self.hold(id::BONUS, 0.0, total, r.bonus);
                }
            }
            Some(s) => {
                let p = if s.points - s.value == r.milestones { settle(s.progress()) } else { 0.0 };
                self.hold(id::BONUS, p, total, r.bonus);
            }
        }
        // 0x19: the character's money (`econ_money_rider`), every tick.
        self.hold(id::MONEY, 0.0, r.money, 0);
        // 4: the multiplier, its pop settling.
        if let Some(s) = self.get(id::MULTIPLIER) {
            let (p, points) = (settle(s.progress()), s.points);
            self.hold(id::MULTIPLIER, p, points, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauges_ease_a_sixtieth_a_tick() {
        let mut f = Feed::default();
        let mut r = Rider { meter: 0.5, ..Default::default() };
        f.tick(&r);
        assert_eq!(f.progress(id::COIL), Some(0.5));
        r.meter = 1.0;
        f.tick(&r);
        assert!((f.progress(id::COIL).unwrap() - (0.5 + METER_STEP)).abs() < 1e-6);
        // The stem shows the pending points too, up to full.
        r.pending = 2.0;
        f.tick(&r);
        assert!(f.progress(id::STEM).unwrap() > f.progress(id::COIL).unwrap() - 1e-6);
    }

    #[test]
    fn the_level_timer_comes_and_goes() {
        let mut f = Feed::default();
        let mut r = Rider { level: 3, level_timer: 20.0, score: 1234, ..Default::default() };
        f.tick(&r);
        assert_eq!(f.get(id::LEVEL_TIMER).map(|r| (r.progress(), r.value)), Some((0.0, 0)));
        f.tick(&r);
        assert_eq!(f.get(id::LEVEL_TIMER).map(|r| r.value), Some(3));
        assert_eq!(f.get(id::LEVEL).map(|r| r.value), Some(2));
        assert_eq!(f.get(id::SCORE).map(|r| r.points), Some(1234));
        r.level_timer = 0.0;
        for _ in 0..70 {
            f.tick(&r);
        }
        assert!(f.get(id::LEVEL_TIMER).is_none());
    }

    #[test]
    fn the_name_shows_for_three_seconds() {
        let mut f = Feed::default();
        f.post_name("Backflip", false);
        for _ in 0..179 {
            f.tick_timers();
        }
        assert_eq!(f.get(id::NAME).map(|r| r.text.as_str()), Some("Backflip"));
        f.tick_timers();
        f.tick_timers();
        assert!(f.get(id::NAME).is_none());
    }

    #[test]
    fn shared_slots_fill_then_take_the_newest() {
        let mut f = Feed::default();
        for k in 0..9 {
            f.message(id::LANDED, 2.5, k, 0);
            f.tick_timers();
        }
        // Nine shared slots (0x23–0x2B), all taken: the next takes the one
        // least far along, the last posted.
        assert_eq!(f.slots[SHARED..].iter().flatten().count(), 9);
        assert_eq!(f.slot_for(id::BANKED), Some(SLOTS - 1));
        f.clear(id::LANDED);
        assert!(!f.active(id::LANDED));
        assert_eq!(f.slot_for(id::BANKED), Some(SHARED));
    }

    #[test]
    fn the_combo_counts_up_to_its_pot() {
        let mut f = Feed::default();
        f.hold_keeping_points(id::COMBO, 0.0, 2);
        let r = Rider { combo: (2, 1000, 1.5), ..Default::default() };
        f.tick(&r);
        let s = f.get(id::COMBO).unwrap();
        assert_eq!((s.points, s.value, s.quarter), (70, 2, 4));
        assert!((s.progress() - SETTLE[1]).abs() < 1e-6);
        for _ in 0..20 {
            f.tick(&r);
        }
        assert_eq!(f.get(id::COMBO).unwrap().points, 1000);
    }

    #[test]
    fn the_modifier_pops_the_bonus_when_it_changes() {
        let mut f = Feed::default();
        let air = |kind| State::Air(Air { turning: true, dpad: true, modifier: Some((kind, 1)) });
        let mut r = Rider { bonus: 10, state: air(1), ..Default::default() };
        f.tick(&r);
        assert_eq!(f.get(id::MODIFIER).map(|s| (s.text.as_str(), s.value)), Some(("STALLED!", 1)));
        f.tick(&r);
        let p = f.progress(id::BONUS).unwrap();
        assert!(p > 0.0);
        r.state = air(4);
        f.tick(&r);
        // Popped again (held at 0, then settled a step).
        assert!(f.progress(id::BONUS).unwrap() < p);
        // Let go: the word stays; landed: it goes.
        r.state = State::Air(Air { turning: true, dpad: false, modifier: None });
        f.tick(&r);
        assert!(f.active(id::MODIFIER));
        r.state = State::Other;
        f.tick(&r);
        assert!(!f.active(id::MODIFIER));
    }

    #[test]
    fn ratings() {
        assert_eq!([999, 1000, 2500, 4000, 7499, 11500].map(rating), [0, 1, 2, 3, 3, 5]);
    }
}
