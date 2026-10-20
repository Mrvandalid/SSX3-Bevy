//! The air ribbon (`cAirStreamerFX`, the rider machine's `+0xAD0`;
//! `docs/code/effects.md`, *The air ribbon*): in the air, a thin ribbon
//! from each end of the board that streams back as the rider moves, added
//! onto the frame; wide, purple and scrolling during a trick boost.

use crate::ribbon::{Blend, Bones, Draw, Strip, Vertex, channel};
use glam::Vec3;

/// The ring's size (0x20 bytes an entry, 800 bytes).
const RING: usize = 25;

/// What the ribbon reads of its rider each tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Input {
    /// Physics mode 1, the air (`rider_physics_mode`).
    pub air: bool,
    /// The riders' tick is even (`game_tick`).
    pub even: bool,
    /// The velocity (`C+0x1E0`).
    pub velocity: Vec3,
    /// A trick boost's time left (`+0x2EC`).
    pub trick_boost: f32,
    pub bones: Bones,
}

/// The ribbon (`fx_air_streamer_init`, its reset `0x2EF3C8`).
#[derive(Debug, Clone, PartialEq)]
pub struct AirRibbon {
    /// The ring (`+0x04`): each entry's two points, 0.7 of the hips' place
    /// taken off; its head (`+0x08`), how many (`+0x0C`), the most (`+0x14`).
    ring: [[Vec3; 2]; RING],
    head: usize,
    count: usize,
    most: usize,
    /// The texture's scroll (`+0x10`).
    scroll: f32,
}

impl AirRibbon {
    /// A reset ribbon: a player's (`C+0x870` ≥ 0) runs to 25 entries, an AI
    /// rider's to 18.
    pub fn new(player: bool) -> Self {
        AirRibbon { ring: [[Vec3::ZERO; 2]; RING], head: 0, count: 0, most: if player { 25 } else { 18 }, scroll: 0.0 }
    }

    /// `fx_air_streamer_step` (`0x2EF3F8`, riders' tick phase 11): in the
    /// air the head is the board's two ends (the board bone ± its X × 90,
    /// the second table's, scaled), and on even ticks the ring advances with
    /// a copy of it; on the ground it shrinks by two a tick. The texture
    /// scrolls by the speed / 6,000.
    pub fn step(&mut self, input: &Input) {
        if input.air {
            let b = &input.bones;
            let base = b.board - b.hips * 0.7;
            let x = b.board_x * b.scale * 90.0;
            self.ring[self.head] = [base + x, base - x];
            if input.even {
                let old = self.head;
                self.head = (self.head + 1) % RING;
                if self.count < self.most {
                    self.count += 1;
                }
                self.ring[self.head] = self.ring[old];
            }
        } else {
            self.count = self.count.saturating_sub(2);
        }
        self.scroll -= input.velocity.length() * 0.000_166_666_66;
        if self.scroll < 0.0 {
            self.scroll += 1.0;
        }
        if self.scroll > 1.0 {
            self.scroll -= 1.0;
        }
    }

    /// `fx_air_streamer_draw` (`0x2EF678`): with more than one entry, a
    /// strip from each end (`gfx_draw_strip`), its width across the board's
    /// Z at each entry, the hips' 0.7 added back, alpha falling off with the
    /// square of the age over the ring's most, T along it; added (Cs × As +
    /// Cd) on layer 8. In a trick boost (or "Test Trick Boost", gp+0x1648,
    /// off) `prbn` repeated, 37.5 cm wide, colour 0.5 (gp+0xA9C), alpha 1,
    /// T from the scroll; otherwise `strm` clamped, 15 cm, white, alpha 0.3,
    /// T from 0.
    pub fn draw(&self, input: &Input) -> Option<Draw> {
        if self.count <= 1 {
            return None;
        }
        let boosted = input.trick_boost > 0.0;
        let (texture, mut t, scale, colour, width) = if boosted { (61, self.scroll, 1.0, 0.5, 37.5) } else { (63, 0.0, 0.3, 1.0, 15.0) };
        let b = &input.bones;
        let hips = b.hips * 0.7;
        let half = b.board_z * b.scale * (width * 0.5);
        let rgb = channel(colour, 255.0);
        let inv = 1.0 / ((self.most - 1) * (self.most - 1)) as f32;
        let (mut first, mut second) = (Strip::new(), Strip::new());
        for k in 0..self.count {
            let idx = (self.head + RING - k) % RING;
            let a = (scale * (1.0 - (k * k) as f32 * inv)).max(0.0);
            let rgba = [rgb, rgb, rgb, channel(a, 128.0)];
            let pair = |at: Vec3| [Vertex { pos: at - half, st: [0.0, t], rgba }, Vertex { pos: at + half, st: [1.0, t], rgba }];
            first.push(pair(self.ring[idx][0] + hips));
            second.push(pair(self.ring[idx][1] + hips));
            t += 1.0 / self.count as f32;
        }
        Some(Draw { texture, clamp: !boosted, blend: Blend::Add, gequal: false, layer: 8, strips: vec![first, second] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flying() -> Input {
        Input {
            air: true,
            even: true,
            velocity: Vec3::new(1200.0, 0.0, 0.0),
            trick_boost: 0.0,
            bones: Bones { hips: Vec3::new(0.0, 0.0, 90.0), board: Vec3::new(0.0, 0.0, 10.0), board_x: Vec3::X, board_z: Vec3::Y, scale: 1.0, ..Default::default() },
        }
    }

    #[test]
    fn the_ring_advances_every_other_tick_in_the_air() {
        let mut r = AirRibbon::new(true);
        let mut input = flying();
        for tick in 0..60 {
            input.even = tick % 2 == 0;
            r.step(&input);
        }
        assert_eq!(r.count, 25);
        let hips = input.bones.hips * 0.7;
        assert!((r.ring[r.head][0] + hips - (input.bones.board + Vec3::X * 90.0)).length() < 1e-4);
        // On the ground it goes two a tick.
        input.air = false;
        r.step(&input);
        assert_eq!(r.count, 23);
        for _ in 0..12 {
            r.step(&input);
        }
        assert_eq!(r.count, 0);
        assert!(r.draw(&input).is_none());
    }

    #[test]
    fn a_trick_boost_widens_and_colours_it() {
        let mut r = AirRibbon::new(false);
        let mut input = flying();
        for tick in 0..10 {
            input.even = tick % 2 == 0;
            r.step(&input);
        }
        let plain = r.draw(&input).expect("a ribbon");
        assert_eq!((plain.texture, plain.clamp, plain.layer), (63, true, 8));
        assert_eq!(plain.strips[0][0][0].rgba, [255, 255, 255, 38]);
        let w = |d: &Draw| (d.strips[0][0][1].pos - d.strips[0][0][0].pos).length();
        assert!((w(&plain) - 15.0).abs() < 1e-4);
        input.trick_boost = 1.0;
        let boosted = r.draw(&input).expect("a ribbon");
        assert_eq!((boosted.texture, boosted.clamp), (61, false));
        assert_eq!(boosted.strips[1][0][0].rgba, [127, 127, 127, 128]);
        assert!((w(&boosted) - 37.5).abs() < 1e-4);
    }

    #[test]
    fn the_scroll_wraps() {
        let mut r = AirRibbon::new(true);
        let mut input = flying();
        input.velocity = Vec3::new(3000.0, 0.0, 0.0);
        for _ in 0..7 {
            r.step(&input);
            assert!((0.0..=1.0).contains(&r.scroll));
        }
    }
}
