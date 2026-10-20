//! The trick boost's board ghosts (the rider's effects object `+0x9C0`;
//! `docs/code/effects.md`, *Trick-boost glow and board ghosts*): while a
//! trick boost runs in the air, the board's outline is kept three deep and
//! drawn as a glowing hull from the newest outline back.
//!
//! **The step** (`fx_trick_glow_step`, `0x2EAAF8`): with the trick boost
//! (`C+0x2EC` > 0) and in the air (physics mode 1), the count rises to at
//! most 3, the newest slot moves one back round the ring of three, and the
//! board bone's matrix (`Model+0x30`, the unscaled table) gives its
//! outline: the corners place ± X × 70 ± Z × 18, and two ends place ∓ Z ×
//! 12; otherwise the count is 0. (The same step lights the rider and sets
//! the board's additive draw, `crate`'s callers.)
//!
//! **The draw** (`fx_trick_glow_draw`, `0x2EAEC0`), with two outlines or
//! more: four strips round the hull, texture 62 `psmr` clamped both ways,
//! ALPHA_1 mode 7 (Cs × As + Cd), no alpha test, depth tested GREATER
//! without writing Z, sorted on layer 7: corners 0–1, 1–2 from the second
//! end, 2–3, and 3–0 from the first end, each outline a pair of vertices
//! in grey at half (127, alpha 64), S 0 or 1 across, T from 1 at the
//! newest to 0 at the oldest; an end white at full (255, alpha 128), S ½,
//! T 0.

use glam::Vec3;

use crate::ribbon::{Blend, Draw, Strip, Vertex};

/// The board bone as the step reads it: its place and its unit X (along
/// the board) and Z (across) axes, in game space.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    pub trick_boost: f32,
    pub air: bool,
    pub board: Vec3,
    pub board_x: Vec3,
    pub board_z: Vec3,
}

/// The ghosts' ring (`+0x0C` the count, `+0x10` the newest slot, `+0x20`
/// three outlines of four corners, `+0xE0` and `+0xF0` the two ends).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ghosts {
    count: usize,
    newest: usize,
    ring: [[Vec3; 4]; 3],
    ends: [Vec3; 2],
}

/// The renderer's texture for the hull (`gfx+0x1048`: `gfx+0xF50` + 4 × 62).
pub const TEXTURE: u8 = 62;

impl Ghosts {
    /// `fx_trick_glow_step`'s outline part.
    pub fn step(&mut self, input: &Input) {
        if input.trick_boost <= 0.0 || !input.air {
            self.count = 0;
            return;
        }
        self.count = (self.count + 1).min(3);
        self.newest = (self.newest + 2) % 3;
        let (p, x, z) = (input.board, input.board_x, input.board_z);
        self.ends = [p - z * 12.0, p + z * 12.0];
        self.ring[self.newest] = [p + x * 70.0 - z * 18.0, p + x * 70.0 + z * 18.0, p - x * 70.0 + z * 18.0, p - x * 70.0 - z * 18.0];
    }

    /// `fx_trick_glow_draw`: none below two outlines.
    pub fn draw(&self) -> Option<Draw> {
        if self.count < 2 {
            return None;
        }
        let grey = [127, 127, 127, 64];
        let vertex = |pos: Vec3, s: f32, t: f32, rgba: [u8; 4]| Vertex { pos, st: [s, t], rgba };
        let tip = |pos: Vec3| vertex(pos, 0.5, 0.0, [255, 255, 255, 128]);
        // Each strip as the vertex list the game sends: the end first where
        // there is one, then each outline's two corners.
        let mut lists: [Vec<Vertex>; 4] = [Vec::new(), vec![tip(self.ends[1])], Vec::new(), vec![tip(self.ends[0])]];
        for k in 0..self.count {
            let c = self.ring[(self.newest + k) % 3];
            let t = 1.0 - k as f32 / (self.count - 1) as f32;
            lists[0].extend([vertex(c[0], 0.0, t, grey), vertex(c[1], 1.0, t, grey)]);
            lists[1].extend([vertex(c[1], 1.0, t, grey), vertex(c[2], 0.0, t, grey)]);
            lists[2].extend([vertex(c[2], 0.0, t, grey), vertex(c[3], 1.0, t, grey)]);
            lists[3].extend([vertex(c[3], 1.0, t, grey), vertex(c[0], 0.0, t, grey)]);
        }
        Some(Draw { texture: TEXTURE, clamp: true, blend: Blend::Add, gequal: false, layer: 7, strips: lists.iter().map(|l| strip(l)).collect() })
    }
}

/// A vertex list as the GS strips it (v₀ v₁ v₂, v₁ v₂ v₃, …) in pairs: an
/// odd last vertex paired with itself, which adds only a degenerate
/// triangle.
fn strip(list: &[Vertex]) -> Strip {
    list.chunks(2).map(|c| [c[0], *c.get(1).unwrap_or(&c[0])]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(boost: f32, air: bool, at: f32) -> Input {
        Input { trick_boost: boost, air, board: Vec3::new(at, 0.0, 100.0), board_x: Vec3::X, board_z: Vec3::Y }
    }

    #[test]
    fn the_ghosts_keep_three_outlines_in_the_air_under_a_trick_boost() {
        let mut g = Ghosts::default();
        g.step(&input(1.0, true, 0.0));
        assert_eq!(g.draw(), None);
        g.step(&input(1.0, true, 50.0));
        let d = g.draw().unwrap();
        assert_eq!((d.texture, d.clamp, d.blend, d.layer, d.strips.len()), (62, true, Blend::Add, 7, 4));
        // The first strip: the newest outline's corners 0 and 1 at T 1,
        // then the older one's at T 0.
        assert_eq!(d.strips[0][0][0].pos, Vec3::new(120.0, -18.0, 100.0));
        assert_eq!((d.strips[0][0][0].st, d.strips[0][1][1].st), ([0.0, 1.0], [1.0, 0.0]));
        // The second starts at the second end, white at full.
        assert_eq!((d.strips[1][0][0].pos, d.strips[1][0][0].rgba), (Vec3::new(50.0, 12.0, 100.0), [255, 255, 255, 128]));
        for k in 0..5 {
            g.step(&input(1.0, true, 100.0 + k as f32));
        }
        assert_eq!(g.count, 3);
        g.step(&input(1.0, false, 0.0));
        assert_eq!(g.draw(), None);
    }
}
