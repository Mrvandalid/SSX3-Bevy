//! The HUD's records on the player's trick object (`trick+0x1B0`, 0x9C
//! bytes each; `docs/code/ui.md`, *The trick messages*), as far as the race
//! HUD reads them: the trick's name (0), the meter's two gauges (5, 6), the
//! score (7), the trick level (8) and its timer (9). The riding code posts
//! them: `trick_hud_tick` (`0x117FE0`) each tick, `trick_name_message`
//! (`0x118FF8`) at a trick's end.

/// The ids read here (ids below 0x22 have a record of their own).
pub const NAME: usize = 0;
pub const STEM: usize = 5;
pub const COIL: usize = 6;
pub const SCORE: usize = 7;
pub const LEVEL: usize = 8;
pub const LEVEL_TIMER: usize = 9;
const OWN: usize = 0x22;

/// `0x117FE0`'s easing steps (`0x49B000`…): how far a gauge moves a tick.
const METER_STEP: f32 = 0.016666668;
const LEVEL_SHARE: f32 = 0.11111111;
const LEVEL_STEP: f32 = 0.0066666673;
const TIMER_SHARE: f32 = 0.05;
const TIMER_STEP: f32 = 0.016666668;
/// The name's time on screen (`0x118FF8`: 3 s).
const NAME_TIME: f32 = 3.0;
/// The records' clock (`0x116FB8`: 1/60 a tick).
const TICK: f32 = 0.016666668;

/// One record.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Record {
    /// `+0x08`, `+0x04`: the time shown and the duration; a held record has
    /// −1 and keeps its progress as −time.
    pub time: f32,
    pub duration: f32,
    /// `+0x0C` and `+0x14`.
    pub value: i32,
    pub points: i32,
    /// `+0x18`.
    pub text: String,
}

impl Record {
    /// time / duration: how far along it is (a held record's set value).
    pub fn progress(&self) -> f32 {
        self.time / self.duration
    }
}

/// What `trick_hud_tick` reads of the rider and its tricks.
#[derive(Debug, Clone, Default)]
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
    pub score: u32,
}

/// The records.
#[derive(Debug, Clone)]
pub struct Feed {
    pub records: Vec<Option<Record>>,
}

impl Default for Feed {
    fn default() -> Self {
        Feed { records: vec![None; OWN] }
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

impl Feed {
    pub fn get(&self, id: usize) -> Option<&Record> {
        self.records.get(id).and_then(Option::as_ref)
    }

    /// A held record (`0x1171A8`): its progress set to `p`.
    fn hold(&mut self, id: usize, p: f32, value: i32, points: i32) {
        let text = self.records[id].take().map(|r| r.text).unwrap_or_default();
        self.records[id] = Some(Record { time: -p, duration: -1.0, value, points, text });
    }

    fn progress(&self, id: usize) -> Option<f32> {
        self.get(id).map(Record::progress)
    }

    /// The records' clock (`0x116FB8`): each timed record on by a tick,
    /// gone at its duration.
    pub fn tick_timers(&mut self) {
        for r in self.records.iter_mut() {
            if let Some(rec) = r
                && rec.duration >= 0.0
            {
                rec.time += TICK;
                if rec.time >= rec.duration {
                    *r = None;
                }
            }
        }
    }

    /// `trick_name_message` (`0x118FF8`): the trick's name, for 3 s.
    pub fn post_name(&mut self, name: &str) {
        self.records[NAME] = Some(Record { time: 0.0, duration: NAME_TIME, text: name.to_string(), ..Default::default() });
    }

    /// `trick_hud_tick`'s gauges (`0x117FE0`).
    pub fn tick(&mut self, r: &Rider) {
        // 5: the meter with the jump's points still to come, 6: the meter.
        let stem = match self.progress(STEM) {
            None => r.meter,
            Some(prev) => ease((r.meter + if r.drain_mode == 3 { 0.0 } else { r.pending }).min(1.0), prev, METER_STEP),
        };
        let coil = match self.progress(COIL) {
            None => r.meter,
            Some(prev) => ease(r.meter, prev, METER_STEP),
        };
        self.hold(STEM, stem, 0, 0);
        self.hold(COIL, coil, 0, 0);
        // 8: the trick level, a ninth of the gauge per level above 1.
        if r.level == 0 {
            self.records[LEVEL] = None;
        } else {
            if self.get(LEVEL).is_none() {
                self.hold(LEVEL, 0.0, 0, 0);
            }
            let level = i32::from(r.level.min(10));
            let target = ((level - 1) as f32 * LEVEL_SHARE).min(1.0);
            let p = ease(target, self.progress(LEVEL).unwrap_or(0.0), LEVEL_STEP);
            self.hold(LEVEL, p, level - 1, 0);
        }
        // 9: the level's timer, 20 s to the gauge.
        match self.progress(LEVEL_TIMER) {
            None => {
                if r.level_timer > 0.0 {
                    self.hold(LEVEL_TIMER, 0.0, 0, 0);
                }
            }
            Some(prev) if prev == 1.0 && r.level_timer == 0.0 => self.records[LEVEL_TIMER] = None,
            Some(prev) => {
                let p = ease(1.0 - r.level_timer * TIMER_SHARE, prev, TIMER_STEP);
                self.hold(LEVEL_TIMER, p, i32::from(r.level.min(11)), 0);
            }
        }
        // 7: the score.
        self.hold(SCORE, 0.0, 0, r.score as i32);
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
        assert_eq!(f.progress(COIL), Some(0.5));
        r.meter = 1.0;
        f.tick(&r);
        assert!((f.progress(COIL).unwrap() - (0.5 + METER_STEP)).abs() < 1e-6);
        // The stem shows the pending points too, up to full.
        r.pending = 2.0;
        f.tick(&r);
        assert!(f.progress(STEM).unwrap() > f.progress(COIL).unwrap() - 1e-6);
    }

    #[test]
    fn the_level_timer_comes_and_goes() {
        let mut f = Feed::default();
        let mut r = Rider { level: 3, level_timer: 20.0, score: 1234, ..Default::default() };
        f.tick(&r);
        assert_eq!(f.get(LEVEL_TIMER).map(|r| (r.progress(), r.value)), Some((0.0, 0)));
        f.tick(&r);
        assert_eq!(f.get(LEVEL_TIMER).map(|r| r.value), Some(3));
        assert_eq!(f.get(LEVEL).map(|r| r.value), Some(2));
        assert_eq!(f.get(SCORE).map(|r| r.points), Some(1234));
        r.level_timer = 0.0;
        for _ in 0..70 {
            f.tick(&r);
        }
        assert!(f.get(LEVEL_TIMER).is_none());
    }

    #[test]
    fn the_name_shows_for_three_seconds() {
        let mut f = Feed::default();
        f.post_name("Backflip");
        for _ in 0..179 {
            f.tick_timers();
        }
        assert_eq!(f.get(NAME).map(|r| r.text.as_str()), Some("Backflip"));
        f.tick_timers();
        f.tick_timers();
        assert!(f.get(NAME).is_none());
    }
}
