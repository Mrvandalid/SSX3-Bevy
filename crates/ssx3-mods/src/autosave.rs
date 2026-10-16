//! The `autosave` mod (`docs/mods.md`): the memory card written by itself
//! when the career in memory changes in a way the game would save, at a
//! safe point, several changes in one write.
//!
//! The game writes the card only from its memory card screens and World
//! Circuit's save question; the port's `Career` keeps the career in memory
//! between them (`docs/deviations.md`, *The save*). With the mod the game's
//! side compares, each frame it may have changed, the card the career would
//! write (the profile and the settings, as the save screens build them)
//! with the card as it was last read or written, and [`Autosave::frame`]
//! decides when to write: never while racing, only once the career has
//! held still a moment ([`SETTLE`]), and with `when` at "after events" only
//! once an event has ended since the last write.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: when to write, and whether World Circuit's save
/// question is still asked.
pub const OPTIONS: [ModOption; 2] = [
    ModOption {
        key: "when",
        label: "Save when",
        about: "Any change: at the first safe point after the career changes (back in the front end, after the results, in free ride). After events: only once an event has ended, with everything since.",
        unit: "",
        kind: OptionKind::Named(&["any change", "after events"]),
        default: 0.0,
    },
    ModOption {
        key: "skip_question",
        label: "Skip the save question",
        about: "World Circuit's Quit to Main leaves without asking whether to save: the mod saves anyway.",
        unit: "",
        kind: OptionKind::Switch,
        default: 1.0,
    },
];

/// When the card is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// At the first safe point after any change.
    AnyChange,
    /// Only once an event has ended since the last write.
    AfterEvents,
}

/// The run's `when`.
pub fn when(options: &Options) -> When {
    if options.get(Mod::Autosave, "when") == 1.0 { When::AfterEvents } else { When::AnyChange }
}

/// Whether World Circuit's save question is skipped (false with the mod
/// off: the game's question).
pub fn skip_question(on: bool, options: &Options) -> bool {
    on && options.get(Mod::Autosave, "skip_question") != 0.0
}

/// Seconds the career must hold still before it is written, so a burst of
/// changes (a results screen's, a few purchases in a row) is one write.
pub const SETTLE: f32 = 2.0;

/// Seconds before a failed write is tried again.
pub const RETRY: f32 = 10.0;

/// The decision, frame by frame.
#[derive(Debug, Clone, Default)]
pub struct Autosave {
    /// The career's card when the mod first looked or last wrote: a career
    /// back at it (or never moved from it) isn't a change.
    base: Option<u64>,
    /// The career's card last frame, and how long it has held.
    seen: Option<u64>,
    still: f32,
    /// An event has ended since the last write.
    ended: bool,
    /// Seconds left before a failed write may be tried again.
    wait: f32,
}

/// Where the game is this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    /// Not mid-race: the front end, a loading screen, a race whose results
    /// are ranked, free ride.
    pub safe: bool,
    /// An event ended this frame (its results ranked, or the race left).
    pub ended: bool,
}

impl Autosave {
    /// One frame: `now` the card the career would write, `card` the card
    /// as last read or written (both as fingerprints), `dt` the frame's
    /// seconds. True: write the card now, then call [`Autosave::written`]
    /// (or [`Autosave::failed`]).
    pub fn frame(&mut self, now: u64, card: u64, at: Point, dt: f32, when: When) -> bool {
        let base = *self.base.get_or_insert(now);
        self.ended |= at.ended;
        if self.seen == Some(now) {
            self.still += dt;
        } else {
            self.seen = Some(now);
            self.still = 0.0;
        }
        self.wait = (self.wait - dt).max(0.0);
        // The card already holds it (the game's own save, a load), or the
        // career is back where it was: nothing to write, and an event's end
        // with nothing new is spent.
        if now == card || now == base {
            self.base = Some(now);
            self.ended = false;
            return false;
        }
        at.safe && (when == When::AnyChange || self.ended) && self.still >= SETTLE && self.wait == 0.0
    }

    /// The card written with the career's `now`.
    pub fn written(&mut self, now: u64) {
        self.base = Some(now);
        self.ended = false;
    }

    /// The write failed: tried again after [`RETRY`] seconds.
    pub fn failed(&mut self) {
        self.wait = RETRY;
    }

    /// Whether a change is waiting to be written (so the career is looked
    /// at again next frame even if it didn't change).
    pub fn waiting(&self) -> bool {
        self.seen.is_some_and(|s| Some(s) != self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RACING: Point = Point { safe: false, ended: false };
    const SAFE: Point = Point { safe: true, ended: false };
    const END: Point = Point { safe: true, ended: true };
    const DT: f32 = 1.0 / 60.0;

    /// Frames of `dt` until a write is asked, at most `n`; the frame's count.
    fn run(a: &mut Autosave, now: u64, card: u64, at: Point, when: When, n: usize) -> Option<usize> {
        (0..n).find(|_| a.frame(now, card, at, DT, when))
    }

    #[test]
    fn nothing_written_without_a_change() {
        let mut a = Autosave::default();
        assert_eq!(run(&mut a, 7, 1, SAFE, When::AnyChange, 600), None);
        assert!(!a.waiting());
    }

    #[test]
    fn a_change_written_once_it_settles_at_a_safe_point() {
        let mut a = Autosave::default();
        a.frame(7, 7, SAFE, DT, When::AnyChange);
        let k = run(&mut a, 8, 7, SAFE, When::AnyChange, 600).unwrap();
        assert!((k as f32 * DT - SETTLE).abs() < 2.0 * DT, "{k}");
        a.written(8);
        assert_eq!(run(&mut a, 8, 8, SAFE, When::AnyChange, 600), None);
    }

    #[test]
    fn never_mid_race_and_the_changes_coalesce() {
        let mut a = Autosave::default();
        a.frame(1, 1, RACING, DT, When::AnyChange);
        // Several changes during the race: none written.
        for now in 2..40 {
            for _ in 0..60 {
                assert!(!a.frame(now, 1, RACING, DT, When::AnyChange));
            }
        }
        assert!(a.waiting());
        // The results: one write, of the last.
        let k = run(&mut a, 39, 1, END, When::AnyChange, 600);
        assert!(k.is_some());
        a.written(39);
        assert_eq!(run(&mut a, 39, 39, SAFE, When::AnyChange, 600), None);
    }

    #[test]
    fn a_burst_waits_for_the_career_to_hold_still() {
        let mut a = Autosave::default();
        a.frame(1, 1, SAFE, DT, When::AnyChange);
        // A change every few frames: never still long enough.
        for f in 0..300u64 {
            assert!(!a.frame(2 + f / 10, 1, SAFE, DT, When::AnyChange));
        }
        assert!(run(&mut a, 2 + 299 / 10, 1, SAFE, When::AnyChange, 600).is_some());
    }

    #[test]
    fn after_events_waits_for_an_events_end() {
        let mut a = Autosave::default();
        a.frame(1, 1, SAFE, DT, When::AfterEvents);
        // A purchase in the front end: kept for the event's end.
        assert_eq!(run(&mut a, 2, 1, SAFE, When::AfterEvents, 600), None);
        a.frame(3, 1, RACING, DT, When::AfterEvents);
        a.frame(3, 1, END, DT, When::AfterEvents);
        assert!(run(&mut a, 3, 1, SAFE, When::AfterEvents, 600).is_some());
        a.written(3);
        // An end with nothing new is spent: a later change waits again.
        a.frame(3, 3, END, DT, When::AfterEvents);
        assert_eq!(run(&mut a, 4, 3, SAFE, When::AfterEvents, 600), None);
    }

    #[test]
    fn the_games_own_save_or_a_load_is_no_change() {
        let mut a = Autosave::default();
        a.frame(1, 1, SAFE, DT, When::AnyChange);
        // The career and the card move together (a load, the save screens).
        assert_eq!(run(&mut a, 5, 5, SAFE, When::AnyChange, 600), None);
        // A change back to the first career: still a change from the card.
        assert!(run(&mut a, 1, 5, SAFE, When::AnyChange, 600).is_some());
    }

    #[test]
    fn a_failed_write_is_tried_again_later() {
        let mut a = Autosave::default();
        a.frame(1, 1, SAFE, DT, When::AnyChange);
        assert!(run(&mut a, 2, 1, SAFE, When::AnyChange, 600).is_some());
        a.failed();
        let k = run(&mut a, 2, 1, SAFE, When::AnyChange, 1200).unwrap();
        assert!((k as f32 * DT - RETRY).abs() < 2.0 * DT, "{k}");
    }

    #[test]
    fn the_question_is_the_games_with_the_mod_off() {
        let o = Options::default();
        assert!(!skip_question(false, &o));
        assert!(skip_question(true, &o));
        assert_eq!(when(&o), When::AnyChange);
    }
}
