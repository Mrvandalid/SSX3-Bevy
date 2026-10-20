//! The crowds (native 88; `docs/code/scripts.md`, *Crowds*): the manager
//! at `[gp−0x6F0]` (`crowd_new` `0x229170`, ticked by `crowd_tick`
//! `0x2294B8`) plays one flipbook on the meshes scripts give it, and fires
//! camera flashes over the crowds scripts list.

use glam::Vec3;

/// The flipbook: `data/textures/crwd.ssh`'s `an00`–`an15`, looped (the
/// animator `0x2DB6F0`/`0x2DB7E8`, tables at `0x445938`, one sequence whose
/// transition leads back to itself), a frame every 3 ticks.
pub const FRAMES: usize = 16;
pub const FRAME_TICKS: u64 = 3;

/// How many flash regions the list takes (`0x229778`), and how many flashes
/// can be alive at once (a ring, `0x229728`).
pub const REGIONS: usize = 64;
pub const FLASHES: usize = 40;

/// A flash: at `centre + a·u + b·v` of its instance's region
/// ([`region`]), alive `left` more ticks (3 at first).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Flash {
    pub instance: u32,
    pub u: f32,
    pub v: f32,
    pub left: i32,
}

/// The crowd manager of a location's scripts.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Crowds {
    /// Meshes showing the flipbook (mode 0, `0x229810`): instance, model
    /// object, mesh. The game points the instance's material slot that mesh
    /// uses at the crowd material (`0x536090`), so every mesh of the
    /// instance with that material shows it.
    pub meshes: Vec<(u32, usize, usize)>,
    /// The flash regions' slots: an instance or none, and a timer counted
    /// down while the slot holds one.
    pub slots: Vec<(Option<u32>, i32)>,
    pub flashes: Vec<Flash>,
    next: usize,
    /// How fast the flashes come: the crowd sound's state (word `+0x18C` of
    /// the sound object's first emitter, `0x2A74F0`: 0 silent, 1 or 2 while
    /// it plays; a fall's negative), which `ssx3-game`'s world sounds set
    /// each tick.
    pub level: i32,
    ticks: u64,
    rng: u32,
}

impl Crowds {
    /// A new manager (`0x2292D0`): every slot's timer 300–599.
    pub fn new(seed: u32) -> Self {
        let mut c = Crowds { meshes: Vec::new(), slots: Vec::new(), flashes: vec![Flash { instance: 0, u: 0.0, v: 0.0, left: 0 }; FLASHES], next: 0, level: 0, ticks: 0, rng: seed | 1 };
        c.slots = (0..REGIONS).map(|_| (None, 300 + c.rand() % 300)).collect();
        c
    }

    fn rand(&mut self) -> i32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 1) as i32
    }

    /// A float in [0, 1) (`0x317518`'s mantissa as 1.x, less 1).
    fn unit(&mut self) -> f32 {
        f32::from_bits(0x3F80_0000 | (self.rand() as u32 & 0x7F_FFFF)) - 1.0
    }

    /// A race's restart (`race_reset` `0x230170` → `crowd_restart`
    /// `0x229488`) on the manager the scripts' start has just filled
    /// again, the old one's (`old`) carried on: `crowd_clear_all` and
    /// `crowd_reset` (`0x2292D0`) empty the regions, draw every slot's
    /// timer 300–599 afresh and clear the flashes and their ring's place,
    /// but leave the flipbook's animator running, and the generator goes
    /// on. (The scripts' start fills the regions after the reset in the
    /// game; drawing the timers after it is the same, as filling a region
    /// draws nothing.)
    pub fn restart_from(&mut self, old: &Crowds) {
        self.ticks = old.ticks;
        self.rng = old.rng;
        self.level = old.level;
        self.next = 0;
        for f in &mut self.flashes {
            f.left = 0;
        }
        for k in 0..self.slots.len() {
            self.slots[k].1 = 300 + self.rand() % 300;
        }
    }

    /// The flipbook's frame now (0–15).
    pub fn frame(&self) -> usize {
        (self.ticks / FRAME_TICKS) as usize % FRAMES
    }

    /// Mode 2 (`0x229778` → `0x229900`): the instance into the first free
    /// slot; none free, nothing.
    pub fn add(&mut self, id: u32) {
        if let Some(s) = self.slots.iter_mut().find(|s| s.0.is_none()) {
            s.0 = Some(id);
        }
    }

    /// Mode 3 (`0x2297C8` → `0x229B80`): its slot freed.
    pub fn remove(&mut self, id: u32) {
        if let Some(s) = self.slots.iter_mut().find(|s| s.0 == Some(id)) {
            s.0 = None;
        }
    }

    /// A tick (`crowd_tick` `0x2294B8`, `0x229520`): the flipbook, the
    /// flashes' lives; each region's timer down by `level·10 + 4`, at 0 a
    /// flash at a random place in it and the timer 300–599 again.
    pub fn tick(&mut self) {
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
                let (u, v) = (self.unit() * 2.0 - 1.0, self.unit() * 2.0 - 1.0);
                self.flashes[self.next] = Flash { instance: id, u, v, left: 3 };
                self.next = (self.next + 1) % FLASHES;
                self.slots[k].1 = 300 + self.rand() % 300;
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
        let mut c = Crowds::new(9);
        c.add(42);
        let mut seen = 0;
        for t in 1..=600u64 {
            c.tick();
            assert_eq!(c.frame(), (t / 3 % 16) as usize);
            seen += c.flashes.iter().filter(|f| f.left == 3).count();
        }
        assert!((4..=9).contains(&seen), "{seen} flashes");
        let r = region([Vec3::ZERO, Vec3::X * 100.0, Vec3::Y * 100.0, Vec3::new(100.0, 100.0, 0.0)]);
        let p = place(r, &c.flashes[0]);
        assert!(p.x.abs() <= 100.0 && p.y.abs() <= 100.0 && p.z == 150.0);
        c.remove(42);
        assert!(c.slots.iter().all(|s| s.0.is_none()));
    }

    /// A restart keeps the flipbook running and the generator going on,
    /// with the flashes gone and every timer drawn again.
    #[test]
    fn restart_resets_but_keeps_the_flipbook() {
        let mut old = Crowds::new(9);
        old.add(42);
        for _ in 0..500 {
            old.tick();
        }
        let mut new = Crowds::new(9);
        new.add(42);
        new.restart_from(&old);
        assert_eq!(new.frame(), old.frame());
        assert!(new.flashes.iter().all(|f| f.left == 0));
        assert!(new.slots.iter().all(|s| (300..600).contains(&s.1)));
        assert_ne!(new.slots.iter().map(|s| s.1).collect::<Vec<_>>(), Crowds::new(9).slots.iter().map(|s| s.1).collect::<Vec<_>>());
    }
}
