//! The voice manager's timers (`docs/code/sound.md`, *The timers*): one
//! table of 48 slots on the timer object at the voice manager's `+0x1D8`
//! (`+0x98` on, 0x2C bytes each), shared by every sound that starts one
//! (`timer_sound` `0x2AD9C8`: the music's change, DJ and retry timers, the
//! riding one-shots' delays). The library's tick list runs the object's
//! tick 100 times a second (`0x2AD6C0` → `sound_timers_tick` `0x2AB610`),
//! in its service's wakes ([`Clock`]), independently of the drawn frame;
//! the pause holds it
//! (`voices_pause_all` `0x29CB50` sets `+0x94`, the resume `0x29CB98`
//! clears it).

use crate::music::TimerCall;

/// The table's slots (`timer_find_free` `0x2AD958` gives a new timer the
/// first free one; none when all 48 run).
pub const SLOTS: usize = 48;

/// What each pass takes off a running timer (`timer_tick` `0x2AB550`: 10
/// integer milliseconds) and the remainder below which it is due.
pub const STEP: i32 = 10;
pub const DUE: i32 = 5;

/// The timers' passes a second: the library's ticks (`0x3B5140`, its
/// tick list).
pub const PASSES_HZ: u32 = crate::snd::TICK_HZ;

/// A timer's callback record (`+0xC`), by who starts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// One of the music's (`0x4A2FE0`, `0x4A2FE8`, `0x4A2FF0`).
    Music(TimerCall),
    /// A delayed one-shot (the meter's tenth `0x29A868`, the trick level
    /// `0x299360`, the knockout `0x298A28`, the time warning): its sound
    /// played when due, then the timer ends.
    Sound(SoundCall),
    /// `rider_place_line_timer` (`0x2A10B0`, record `0x4A3080`, from
    /// `pa_finish_line` in the rival challenges): the rider of the timer's
    /// first argument says `rider_place_line`; then it ends.
    PlaceLine,
}

/// A delayed one-shot's arguments: the bank, slot and volume, its pitch
/// (SPU units) and its mix category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundCall {
    pub bank: u8,
    pub slot: u16,
    pub volume: i32,
    pub pitch: i32,
    pub category: u8,
}

/// A running timer (`timer_init` `0x2AD5B0` copies the delay to both).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timer {
    pub call: Call,
    /// `+8` the time left (ms) and `+4` the delay it reloads with when its
    /// call asks to run again.
    pub left: i32,
    pub delay: i32,
    /// `+0x1C` and `+0x20`, the two of its five arguments the music's calls
    /// read.
    pub a: i32,
    pub b: i32,
}

/// The timer object: its slots, its pass count (`+0x88`) and its hold
/// (`+0x94`).
#[derive(Debug, Clone)]
pub struct Timers {
    slots: [Option<Timer>; SLOTS],
    pub count: u32,
    pub held: bool,
}

impl Default for Timers {
    fn default() -> Self {
        Timers { slots: [None; SLOTS], count: 0, held: false }
    }
}

impl Timers {
    /// `timer_sound` (`0x2AD9C8`): a timer due in `delay` ms in the first
    /// free slot; false when every slot runs.
    pub fn start(&mut self, delay: i32, call: Call, a: i32, b: i32) -> bool {
        let Some(slot) = self.slots.iter_mut().find(|t| t.is_none()) else { return false };
        *slot = Some(Timer { call, left: delay, delay, a, b });
        true
    }

    /// [`Timers::start`], giving the slot it took.
    pub fn start_at(&mut self, delay: i32, call: Call, a: i32, b: i32) -> Option<usize> {
        let n = self.slots.iter().position(Option::is_none)?;
        self.slots[n] = Some(Timer { call, left: delay, delay, a, b });
        Some(n)
    }

    /// The second argument of the timer in `slot` set, if that slot still
    /// runs a timer of `call`.
    pub fn set_b(&mut self, slot: usize, call: Call, b: i32) {
        if let Some(t) = self.slots.get_mut(slot).and_then(Option::as_mut).filter(|t| t.call == call) {
            t.b = b;
        }
    }

    /// `0x2ADAC8`: every timer cleared.
    pub fn clear(&mut self) {
        self.slots = [None; SLOTS];
    }

    /// Clears the timers whose call `drop` names (the port's reset of its
    /// riding sounds, which keeps the music's).
    pub fn cancel(&mut self, mut drop: impl FnMut(&Call) -> bool) {
        for s in &mut self.slots {
            if s.as_ref().is_some_and(|t| drop(&t.call)) {
                *s = None;
            }
        }
    }

    /// The timers running, in slot order.
    pub fn running(&self) -> impl Iterator<Item = &Timer> {
        self.slots.iter().flatten()
    }

    /// One of the driver's passes (`sound_timers_tick` `0x2AB610`): unless
    /// held, the count goes up and each slot in order is ticked
    /// (`timer_tick` `0x2AB550`): a running timer loses [`STEP`] ms and,
    /// with less than [`DUE`] left, makes its call (given the table, which
    /// it may start timers in); a call returning false runs again after
    /// its delay (the remainder + the delay), true ends it. A timer a call
    /// starts in a later slot is ticked in the same pass.
    pub fn pass(&mut self, mut call: impl FnMut(&mut Timers, &Timer) -> bool) {
        if self.held {
            return;
        }
        self.count = self.count.wrapping_add(1);
        for i in 0..SLOTS {
            let Some(t) = self.slots[i].as_mut() else { continue };
            t.left -= STEP;
            if t.left >= DUE {
                continue;
            }
            let t = *t;
            if call(self, &t) {
                self.slots[i] = None;
            } else if let Some(t) = self.slots[i].as_mut() {
                t.left += t.delay;
            }
        }
    }
}

/// The library's clock counted off the port's 60 Hz ticks: its service
/// (`0x3C14F8`, the driver's thread) wakes once per AutoDMA half of the
/// IOP driver's, 512 SPU samples ([`crate::snd::PASS_SAMPLES`]): 93.75
/// times a second, 25 wakes in 16 game ticks. Each wake runs the
/// library's ticks it owes (`0x3B5090(94)`, [`crate::snd::Pacer`]: one, or
/// two for 6 wakes in 94); each tick (`0x3B5140`) runs the tick list
/// (`snd_tick_add` `0x3B5460`: the timers' `0x2AD6C0`, the sequencer's)
/// before every voice's. So the timers and the crowd's sequences step on
/// one clock, 99.73 times a second in the service's bunches, whether or
/// not the timers are held. The wakes' phase against the game's ticks
/// isn't known (the SPU's samples count from the driver's start at boot);
/// the count starts with the race.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clock {
    /// The SPU's samples since the last wake.
    owed: u32,
    pacer: crate::snd::Pacer,
    /// The library's ticks so far.
    pub ticks: u64,
}

impl Clock {
    /// A game tick: the library's ticks the service's wakes in it ran.
    pub fn tick(&mut self) -> u32 {
        self.owed += crate::snd::SPU_RATE / crate::frame::TICKS_HZ;
        let wakes = self.owed / crate::snd::PASS_SAMPLES;
        self.owed %= crate::snd::PASS_SAMPLES;
        let n: u32 = (0..wakes).map(|_| self.pacer.pass()).sum();
        self.ticks += u64::from(n);
        n
    }

    /// `n` library ticks the service's wakes ran, counted on the voices'
    /// clock (the output's frames) rather than off the game's ticks.
    pub fn advance(&mut self, n: u32) -> u32 {
        self.ticks += u64::from(n);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(slot: u16) -> Call {
        Call::Sound(SoundCall { bank: 0, slot, volume: 127, pitch: 0x1000, category: 9 })
    }

    /// 25 wakes in 16 game ticks (one or two a tick), so 1,500 in 16 s,
    /// which run 1,595 library ticks (100 for 94 wakes): one to three a
    /// game tick.
    #[test]
    fn the_clock_wakes_93_75_times_a_second() {
        let mut c = Clock::default();
        for _ in 0..16 {
            c.tick();
        }
        assert_eq!((c.pacer.passes(), c.owed), (25, 0));
        let mut c = Clock::default();
        let passes: Vec<u32> = (0..960).map(|_| c.tick()).collect();
        assert_eq!(c.ticks, 1595);
        assert!(passes.iter().all(|&p| (1..=3).contains(&p)));
        assert!(passes.contains(&3));
    }

    /// The riding delays fire on their 15th, 25th and 40th passes; 5 left
    /// does not fire, 4 does.
    #[test]
    fn delays_and_the_strict_boundary() {
        for (delay, passes) in [(150, 15), (250, 25), (400, 40)] {
            let mut t = Timers::default();
            t.start(delay, sound(1), 0, 0);
            let fired = (1..=passes).find(|_| {
                let mut hit = false;
                t.pass(|_, _| {
                    hit = true;
                    true
                });
                hit
            });
            assert_eq!(fired, Some(passes));
            assert_eq!(t.running().count(), 0);
        }
        let mut t = Timers::default();
        t.start(15, sound(1), 0, 0);
        let mut hits = 0;
        t.pass(|_, _| {
            hits += 1;
            true
        });
        assert_eq!(hits, 0); // 5 left
        t.start(14, sound(2), 0, 0);
        t.pass(|_, _| {
            hits += 1;
            true
        });
        assert_eq!(hits, 2); // −5 and 4 left
    }

    /// One table: the first free slot whoever starts; a reload; a timer
    /// a call starts in a later slot runs in the same pass; held, no pass
    /// counts.
    #[test]
    fn one_table_for_every_caller() {
        let mut t = Timers::default();
        t.start(10, Call::Music(TimerCall::Retry), 0, 0);
        t.start(1000, sound(1), 0, 0);
        t.cancel(|c| matches!(c, Call::Music(_)));
        t.start(30, Call::Music(TimerCall::Change), 0, 0);
        assert_eq!(t.running().next().map(|x| x.call), Some(Call::Music(TimerCall::Change)));
        let mut seen = Vec::new();
        t.pass(|_, _| true);
        t.pass(|_, _| true);
        t.pass(|table, x| {
            seen.push(x.call);
            if x.call == Call::Music(TimerCall::Change) {
                table.start(10, sound(7), 0, 0);
            }
            false
        });
        assert_eq!(seen, [Call::Music(TimerCall::Change), sound(7)]);
        assert_eq!(t.running().find(|x| x.call == Call::Music(TimerCall::Change)).map(|x| x.left), Some(30));
        t.held = true;
        let count = t.count;
        t.pass(|_, _| panic!("held"));
        assert_eq!(t.count, count);
    }
}
