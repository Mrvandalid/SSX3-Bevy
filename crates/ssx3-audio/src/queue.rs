//! The sound object's category queue (`sound_queue` `0x295350`, the ring
//! at `+0x597C`–`+0x5988`): a ring of 200 words holding five-word entries
//! [category, voice, deadline, stop, sub-index]. A one-shot that mustn't
//! overlap its kind asks whether an entry of its category still plays
//! (`sound_category_playing` `0x294D50`), and queues itself after it
//! starts. The ring is a ring of words, not of entries: a full ring drops
//! its oldest five words, stopping the second one's voice, and a word that
//! finds the ring full is lost, as the game's.
//!
//! A voice is the library's handle (here the caller's id): 0 counts as
//! always playing (a marker), a negative one never. Deadlines are in the
//! timer object's pass count (`+0x88`, [`crate::timer::Timers::count`]),
//! −1 for none.

/// The ring's words (`0x284BF0`: 0xC8, a buffer of 0x320 bytes).
pub const WORDS: usize = 200;

/// The categories the game queues (the riding sounds' and the restart's;
/// the world's impacts and once-sounds queue under their instance).
pub mod cat {
    /// `audio_race_restart`'s marker (voice 0, no deadline), which Go
    /// gives a deadline.
    pub const RESTART: i32 = 0;
    /// Taking first place (`sound_place_change`).
    pub const FIRST_PLACE: i32 = 1;
    /// A grunt (`sound_grunt`).
    pub const GRUNT: i32 = 3;
    /// A punch (`sound_punch`).
    pub const PUNCH: i32 = 5;
    /// A wall hit (`sound_wall_hit`).
    pub const WALL: i32 = 6;
    /// A bump (`sound_bump`).
    pub const BUMP: i32 = 7;
}

/// The ring (`+0x5980` the words, `+0x5984` the head, `+0x5988` the tail).
#[derive(Debug, Clone)]
pub struct Queue {
    words: [i32; WORDS],
    head: usize,
    tail: usize,
}

impl Default for Queue {
    fn default() -> Self {
        Queue { words: [0; WORDS], head: 0, tail: 0 }
    }
}

impl Queue {
    /// The words queued.
    pub fn len(&self) -> usize {
        (self.head + WORDS - self.tail) % WORDS
    }

    pub fn is_empty(&self) -> bool {
        self.head == self.tail
    }

    fn full(&self) -> bool {
        (self.head + 1) % WORDS == self.tail
    }

    /// A word in at the head, unless full.
    fn put(&mut self, w: i32) {
        if !self.full() {
            self.words[self.head] = w;
            self.head = (self.head + 1) % WORDS;
        }
    }

    /// The word at the tail taken, −1 when empty.
    fn take(&mut self) -> i32 {
        if self.is_empty() {
            return -1;
        }
        let w = self.words[self.tail];
        self.tail = (self.tail + 1) % WORDS;
        w
    }

    /// The `i`-th word from the tail, −1 past the end.
    fn peek(&self, i: usize) -> i32 {
        if self.is_empty() || self.len() <= i { -1 } else { self.words[(self.tail + i) % WORDS] }
    }

    /// `sound_queue` (`0x295350(sound, cat, voice, deadline, stop, sub)`):
    /// with the ring full, its oldest word dropped, the next taken as a
    /// voice and stopped (`0x2AD318` at once), three more dropped; then
    /// the five words put, each only while there's room.
    pub fn push(&mut self, cat: i32, voice: i32, deadline: i32, stop: i32, sub: i32, mut stop_voice: impl FnMut(i32)) {
        if self.full() {
            self.take();
            let v = self.take();
            stop_voice(v);
            for _ in 0..3 {
                self.take();
            }
        }
        for w in [cat, voice, deadline, stop, sub] {
            self.put(w);
        }
    }

    /// `sound_category_playing` (`0x294D50(sound, cat, sub)`): an entry
    /// (every fifth word from the tail) of that category and sub-index
    /// whose voice is 0 or still plays (`voice_find`).
    pub fn playing(&self, cat: i32, sub: i32, plays: impl Fn(i32) -> bool) -> bool {
        let n = self.len();
        (0..n).step_by(5).any(|i| self.peek(i) == cat && self.peek(i + 4) == sub && {
            let v = self.peek(i + 1);
            v == 0 || plays(v)
        })
    }

    /// `sound_queue_tick` (`0x294F30`, each audio frame in a race): for
    /// each whole entry the ring holds, its five words taken; one whose
    /// voice is 0 or still plays is put back while `now` is before its
    /// deadline (or it has none), else, its stop word set, its voice
    /// stopped. The rest are dropped.
    pub fn tick(&mut self, now: i32, plays: impl Fn(i32) -> bool, mut stop_voice: impl FnMut(i32)) {
        for _ in 0..self.len() / 5 {
            let [c, v, d, f, s] = [(); 5].map(|_| self.take());
            if v < 0 || !(v == 0 || plays(v)) {
                continue;
            }
            if now < d || d == -1 {
                for w in [c, v, d, f, s] {
                    self.put(w);
                }
            } else if f != 0 {
                stop_voice(v);
            }
        }
    }

    /// `sound_queue_set_deadline` (`0x295678(sound, cat, deadline, sub)`):
    /// the entries of that category and sub-index given the deadline. (It
    /// turns the ring over once a word queued, five words at a time.)
    pub fn set_deadline(&mut self, cat: i32, deadline: i32, sub: i32) {
        for _ in 0..self.len() {
            let [c, v, mut d, f, s] = [(); 5].map(|_| self.take());
            if c == cat && s == sub {
                d = deadline;
            }
            for w in [c, v, d, f, s] {
                self.put(w);
            }
        }
    }

    /// The port's pass count starts again with each race where the game's
    /// runs on: each entry's deadline moved back by the count left behind,
    /// so it keeps the time it had left.
    pub fn rebase(&mut self, by: i32) {
        for i in (2..self.len()).step_by(5) {
            let d = &mut self.words[(self.tail + i) % WORDS];
            if *d != -1 {
                *d = d.saturating_sub(by);
            }
        }
    }

    /// The voices the ring names (every word but the markers' and the
    /// dropped' could be one; the caller keeps those it has).
    pub fn words(&self) -> impl Iterator<Item = i32> + '_ {
        (0..self.len()).map(|i| self.peek(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An entry plays while its voice does and its deadline is ahead; a
    /// marker (voice 0) plays until its deadline; the sub-index must match.
    #[test]
    fn entries_live_and_expire() {
        let mut q = Queue::default();
        q.push(cat::PUNCH, 7, 50, 0, 0, |_| panic!());
        q.push(cat::RESTART, 0, -1, 0, 0, |_| panic!());
        let plays = |v: i32| v == 7;
        assert!(q.playing(cat::PUNCH, 0, plays));
        assert!(!q.playing(cat::PUNCH, 1, plays));
        assert!(q.playing(cat::RESTART, 0, |_| false));
        q.tick(49, plays, |_| panic!());
        assert_eq!(q.len(), 10);
        q.tick(50, plays, |_| panic!());
        assert!(!q.playing(cat::PUNCH, 0, plays));
        assert!(q.playing(cat::RESTART, 0, plays));
        // Go gives the marker a deadline.
        q.set_deadline(cat::RESTART, 100, 0);
        q.tick(99, plays, |_| panic!());
        assert!(q.playing(cat::RESTART, 0, plays));
        q.tick(100, plays, |_| panic!());
        assert!(q.is_empty());
        // A voice that ended drops its entry at the next tick.
        q.push(cat::WALL, 3, -1, 0, 0, |_| panic!());
        q.tick(0, |_| false, |_| panic!());
        assert!(q.is_empty());
    }

    /// A full ring (199 words: 39 entries and 4 words of a 40th) drops its
    /// oldest entry and stops its voice; an expired entry with its stop
    /// word set is stopped.
    #[test]
    fn full_ring_and_stops() {
        let mut q = Queue::default();
        for v in 1..=40 {
            q.push(1, v, -1, 0, 0, |_| panic!("not full yet"));
        }
        assert_eq!(q.len(), 199);
        let mut stopped = Vec::new();
        q.push(2, 99, -1, 0, 0, |v| stopped.push(v));
        assert_eq!(stopped, [1]);
        // 194 + 5 words: the new entry fits whole.
        assert_eq!((q.len(), q.peek(194), q.peek(195)), (199, 2, 99));
        let mut q = Queue::default();
        q.push(4, 5, 10, 1, 0, |_| panic!());
        q.tick(10, |_| true, |v| stopped.push(v));
        assert_eq!(stopped, [1, 5]);
    }
}
