//! The crowds (native 88; `docs/code/scripts.md`, *Crowds*): the race's
//! one manager at `[gp−0x6F0]` (`crowd_new` `0x229170` at the load,
//! ticked by `crowd_tick` `0x2294B8` after the script manager's tick)
//! plays one flipbook for every crowd mesh and fires camera flashes over
//! the crowds scripts list, drawing on `rand_clock` (the scripts' show
//! generator, [`crate::world::Runtime::show`]).

use crate::rand::Rand;
use glam::Vec3;

/// The flipbook: `data/textures/crwd.ssh`'s `an00`–`an15`, looped (the
/// animator `0x2DB6F0`/`0x2DB7E8`, tables at `0x445938`, one sequence whose
/// transition leads back to itself), a frame every 3 ticks.
pub const FRAMES: usize = 16;
pub const FRAME_TICKS: u64 = 3;

/// The manager's region slots (128: `crowd_reset` draws a timer for each,
/// `crowd_flash_regions_tick` walks them all), of which the list fills the
/// first 64 (`crowd_list_add` `0x229778`); and how many flashes can be
/// alive at once (a ring, `crowd_flash_add` `0x229728`).
pub const SLOTS: usize = 128;
pub const REGIONS: usize = 64;
pub const FLASHES: usize = 40;

/// An instance as the manager keeps it: its location and index (the
/// game's id word, index << 8 | location).
pub type Instance = (u8, u32);

/// A flash: at `centre + a·u + b·v` of its instance's region
/// ([`region`]), alive `left` more ticks (3 at first).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Flash {
    pub instance: Instance,
    pub u: f32,
    pub v: f32,
    pub left: i32,
}

const NO_FLASH: Flash = Flash { instance: (0, 0), u: 0.0, v: 0.0, left: 0 };

/// The race's crowd manager.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Crowds {
    /// The region slots: an instance or none, and a timer counted down
    /// while the slot holds one.
    pub slots: Vec<(Option<Instance>, i32)>,
    pub flashes: Vec<Flash>,
    next: usize,
    /// How fast the flashes come: the crowd sound's state (word `+0x18C` of
    /// the sound object's first emitter, `0x2A74F0`: 0 silent, 1 or 2 while
    /// it plays; a fall's negative), which `ssx3-game`'s world sounds set
    /// each tick. (Its size also picks the flipbook's transition set, the
    /// animator's word 0, but every set's first transition is 0 at
    /// `0x445A20`: the same loop.)
    pub level: i32,
    /// Ticks since the load: the flipbook's animator steps on the main
    /// loop's counter from when it was made (`texanim_player_init`
    /// `0x2DB6F0`).
    ticks: u64,
}

impl Default for Crowds {
    fn default() -> Self {
        Crowds { slots: vec![(None, 0); SLOTS], flashes: vec![NO_FLASH; FLASHES], next: 0, level: 0, ticks: 0 }
    }
}

/// A timer, 300–599 (`rand_clock() % 300 + 300`, `divu`).
fn timer(show: &mut Rand) -> i32 {
    (show.draw() % 300) as i32 + 300
}

/// `rand_clock`'s low 23 bits as a float's mantissa in [1, 2), less 1.
fn unit(show: &mut Rand) -> f32 {
    f32::from_bits(0x3F80_0000 | (show.draw() & 0x7F_FFFF)) - 1.0
}

impl Crowds {
    /// The manager made at the load (`crowd_new` `0x229170`): the
    /// flipbook's animator from now, then `crowd_reset`.
    pub fn new(show: &mut Rand) -> Self {
        let mut c = Crowds::default();
        c.reset(show);
        c
    }

    /// `crowd_reset` (`0x2292D0`; with `crowd_clear_all` `0x229388` before
    /// it, `crowd_restart` `0x229488` from `race_reset`): the level 0, every
    /// slot emptied with its timer drawn 300–599 in turn, the flashes and
    /// their ring's place cleared; the flipbook's animator runs on.
    pub fn reset(&mut self, show: &mut Rand) {
        self.level = 0;
        for s in &mut self.slots {
            *s = (None, timer(show));
        }
        self.next = 0;
        self.flashes.fill(NO_FLASH);
    }

    /// The flipbook's frame now (0–15).
    pub fn frame(&self) -> usize {
        (self.ticks / FRAME_TICKS) as usize % FRAMES
    }

    /// Mode 2 (`crowd_list_add` `0x229778` → `crowd_region` `0x229900`):
    /// the instance into the first free of the first 64 slots (it may come
    /// twice); none free, nothing.
    pub fn add(&mut self, id: Instance) {
        if let Some(s) = self.slots[..REGIONS].iter_mut().find(|s| s.0.is_none()) {
            s.0 = Some(id);
        }
    }

    /// Mode 3 (`crowd_list_remove` `0x2297C8` → `0x229B80`): its first
    /// slot freed.
    pub fn remove(&mut self, id: Instance) {
        if let Some(s) = self.slots.iter_mut().find(|s| s.0 == Some(id)) {
            s.0 = None;
        }
    }

    /// `crowd_drop_location` (`0x2293F8`, from `race_location_unloaded`):
    /// every slot holding an instance of that location freed.
    pub fn drop_location(&mut self, location: u8) {
        for s in &mut self.slots {
            if s.0.is_some_and(|(l, _)| l == location) {
                s.0 = None;
            }
        }
    }

    /// A tick (`crowd_tick` `0x2294B8`): the flipbook, the flashes' lives,
    /// then `crowd_flash_regions_tick` (`0x229520`): each listed slot's
    /// timer down by `|level|·10 + 4`, at 0 or under a flash at a random
    /// place in its region (two draws) and the timer drawn 300–599 again.
    pub fn tick(&mut self, show: &mut Rand) {
        self.ticks += 1;
        for f in &mut self.flashes {
            if f.left > 0 {
                f.left -= 1;
            }
        }
        let step = self.level.abs() * 10 + 4;
        for k in 0..self.slots.len() {
            let Some(id) = self.slots[k].0 else { continue };
            self.slots[k].1 -= step;
            if self.slots[k].1 < 1 {
                let u = unit(show) * 2.0 - 1.0;
                let v = unit(show) * 2.0 - 1.0;
                self.flashes[self.next] = Flash { instance: id, u, v, left: 3 };
                self.next = (self.next + 1) % FLASHES;
                self.slots[k].1 = timer(show);
            }
        }
    }
}

/// A flash region from the four corners of the crowd's quad (its model's
/// object 0, mesh 0, vertices 0–3 under the instance's matrix; renderer
/// `+0x30C`): the middle of corners 0 and 3, 150 cm up; corner 1 and 2's
/// edges from corner 0, × 0.45 (`0x229900`).
pub fn region(quad: [Vec3; 4]) -> (Vec3, Vec3, Vec3) {
    let centre = quad[0] + (quad[3] - quad[0]) * 0.5 + Vec3::new(0.0, 0.0, 150.0);
    (centre, (quad[1] - quad[0]) * 0.45, (quad[2] - quad[0]) * 0.45)
}

/// A flash's place in its region.
pub fn place((centre, a, b): (Vec3, Vec3, Vec3), f: &Flash) -> Vec3 {
    centre + a * f.u + b * f.v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The flipbook loops every 48 ticks; a listed crowd flashes about every
    /// 75–150 ticks in silence, each flash 3 ticks long, inside its region.
    #[test]
    fn crowds_animate_and_flash() {
        let mut show = Rand::seeded(9);
        let mut c = Crowds::new(&mut show);
        c.add((11, 42));
        let mut seen = 0;
        for t in 1..=600u64 {
            c.tick(&mut show);
            assert_eq!(c.frame(), (t / 3 % 16) as usize);
            seen += c.flashes.iter().filter(|f| f.left == 3).count();
        }
        assert!((4..=9).contains(&seen), "{seen} flashes");
        let r = region([Vec3::ZERO, Vec3::X * 100.0, Vec3::Y * 100.0, Vec3::new(100.0, 100.0, 0.0)]);
        let p = place(r, &c.flashes[0]);
        assert!(p.x.abs() <= 100.0 && p.y.abs() <= 100.0 && p.z == 150.0);
        c.remove((11, 42));
        assert!(c.slots.iter().all(|s| s.0.is_none()));
    }

    /// The load and a restart each draw the 128 timers; a restart keeps
    /// the flipbook running, with the flashes gone; a location dropped
    /// frees its slots only.
    #[test]
    fn reset_draws_every_slot_and_keeps_the_flipbook() {
        let mut show = Rand::seeded(9);
        let mut c = Crowds::new(&mut show);
        let mut by_hand = Rand::seeded(9);
        for _ in 0..SLOTS {
            by_hand.draw();
        }
        assert_eq!(show, by_hand);
        c.add((11, 42));
        c.add((23, 7));
        for _ in 0..500 {
            c.tick(&mut show);
        }
        let frame = c.frame();
        c.reset(&mut show);
        assert_eq!(c.frame(), frame);
        assert!(c.flashes.iter().all(|f| f.left == 0));
        assert!(c.slots.iter().all(|s| s.0.is_none() && (300..600).contains(&s.1)));
        c.add((11, 1));
        c.add((23, 2));
        c.drop_location(23);
        assert_eq!(c.slots.iter().filter(|s| s.0.is_some()).count(), 1);
    }
}
