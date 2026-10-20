//! An AI rider's anger (`cAngerFX`, the rider's effects object `+0xAF0`;
//! `docs/code/effects.md`, *Anger*): over the head of an AI rider angry at
//! the player a view follows, an exclamation mark coloured by how angry,
//! fading in and out and swelling in bursts when the anger rises.
//!
//! **The step** (`fx_anger_step`, `0x2D4930`), for AI riders only: for each
//! view, the AI's aggression toward the view's rider (`ai_aggression`)
//! picks a colour (`0x4D5530`…: red at 4 or more, orange at 3, yellow at 2,
//! else white); at 2 or more the strength rises toward 1 by 0.1 a tick,
//! below it falls toward 0 by 0.0667, and the colour's first word (its
//! alpha) is the strength × 0.8. Three flicker counters (41, 31 and 24
//! ticks) run through tables of swells (`0x488810`…), and the mark's width
//! and height are the strength × a product of three of them.
//!
//! **The draw** (`fx_anger_draw`, `0x2D4D70`), for the current view's
//! record while its strength isn't 0, with the head 0–2000 cm in front of
//! the camera (faded out over the last 500): a quad facing the camera,
//! from 35 cm above the head bone up, texture 23 `exlm`
//! (`data/textures/particle.ssh`), its colour × 255 and alpha × 128, in
//! the default render state (ALPHA_1 mode 5) without Z writes, sorted on
//! layer 7.

use glam::Vec3;

use crate::ribbon::{Blend, Draw, Vertex, channel};

/// The renderer's texture the mark draws with (`gfx+0xFAC`): `exlm` of
/// `data/textures/particle.ssh`.
pub const TEXTURE: (u8, &str) = (23, "exlm");

/// The colour slots (`0x4D5530`, `0x4D5540`, `0x4D5550`, `0x4D5560`, filled
/// by the area's static initialiser `0x2F68B0`) for aggression 4 and more,
/// 3, 2 and below 2: (A, R, G, B), the A overwritten by the step.
const COLOURS: [[f32; 4]; 4] = [[1.0, 1.0, 0.0, 0.0], [1.0, 1.0, 0.5, 0.0], [1.0, 1.0, 1.0, 0.0], [1.0, 1.0, 1.0, 1.0]];

/// The first counter's swells (41 ticks): the width's (`0x488810`) and the
/// height's (`0x4888B8`).
const SWELL_A: [[f32; 41]; 2] = [
    [
        1.0, 0.74572134, 0.4315643, 0.23716402, 0.34215567, 1.4631771, 3.486589, 5.3466115, 5.977464, 5.5055127, 4.8383946, 4.082237, 3.343165, 2.727306, 2.2472274, 1.8476626, 1.5329857, 1.3075714, 1.1762363, 1.1209881, 1.1119888, 1.1193999, 1.1133832, 1.0962139,
        1.0877845, 1.0846819, 1.0834928, 1.080804, 1.0771741, 1.0748949, 1.0731547, 1.0711411, 1.0680422, 1.0630459, 1.054987, 1.0442045, 1.032143, 1.0202473, 1.0099618, 1.0027312, 1.0,
    ],
    [
        1.0, 0.78541106, 0.5127793, 0.26916894, 0.14164433, 0.21726975, 0.5344968, 1.0252376, 1.6167473, 2.236281, 2.8110936, 3.2684405, 3.4442286, 3.212196, 2.585199, 1.7655294, 1.0213399, 0.62078387, 0.6657242, 0.9763196, 1.3981665, 1.7768615, 1.9580013, 1.8772476,
        1.6375364, 1.3353745, 1.0672685, 0.9297254, 1.0169306, 1.2579852, 1.5017705, 1.5971669, 1.4923958, 1.2806594, 1.0283107, 0.80170196, 0.66718614, 0.6818654, 0.8004171, 0.9355568, 1.0,
    ],
];

/// The second counter's (31 ticks; `0x488960`, `0x4889E0`).
const SWELL_B: [[f32; 31]; 2] = [
    [
        1.0, 1.0216318, 1.0206712, 1.0197107, 1.0413425, 1.1081592, 1.242753, 1.6629074, 2.321741, 2.8448508, 3.0530891, 2.8949835, 1.9171548, 1.2358817, 1.6573304, 2.3909924, 3.2134485, 3.9012792, 4.2310653, 3.7340233, 2.6561522, 1.8462037, 1.5306742, 1.3409111, 1.2329432,
        1.1627989, 1.0865071, 1.0241576, 1.0070556, 1.0080526, 1.0,
    ],
    [
        1.0, 0.8624859, 0.702139, 0.54179215, 0.40427807, 0.31242952, 0.28907934, 0.39425203, 0.61896676, 0.8825481, 1.1043205, 1.2036088, 0.9528453, 0.5112467, 0.3783129, 0.76113534, 1.3896563, 2.0476522, 2.5188992, 2.6792345, 2.6357045, 2.5188992, 2.3841097, 2.2112546, 2.0178635,
        1.8214667, 1.6395946, 1.4747077, 1.3153633, 1.1582359, 1.0,
    ],
];

/// The third counter's (24 ticks; `0x488A60`, `0x488AC0`).
const SWELL_C: [[f32; 24]; 2] = [
    [
        1.0, 0.52041924, 0.20647466, 0.16234334, 0.14726889, 0.14451852, 0.14855666, 0.15568754, 0.16221537, 0.16235925, 0.15525848, 0.14459749, 0.13406073, 0.12733263, 0.12809762, 0.14004016, 0.16684468, 0.21219563, 0.29110163, 0.40773183, 0.5495115, 0.7038659,
        0.85822034, 1.0,
    ],
    [
        1.0, 0.60010296, 0.29205325, 0.17565846, 0.31888503, 0.9133091, 1.6568657, 2.036873, 1.9558268, 1.708363, 1.370012, 1.0163039, 0.72276837, 0.56493574, 0.52071023, 0.5133105, 0.53623784, 0.5829936, 0.6470791, 0.7219957, 0.8012448, 0.8783276, 0.9467456, 1.0,
    ],
];

/// One view's record (0x2C bytes; two views, zeroed by the reset
/// `0x2D4908`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Record {
    /// `+0x00`: the strength, 0 to 1.
    pub strength: f32,
    /// `+0x04`: the colour slot, (A, R, G, B), A the strength × 0.8.
    pub colour: [f32; 4],
    /// `+0x14`, `+0x18`: the swells of the width and the height.
    pub width: f32,
    pub height: f32,
    /// `+0x1C`: the aggression last tick (an int).
    pub aggression: i32,
    /// `+0x20`–`+0x28`: the three flicker counters (ints; 0 idle).
    pub counters: [i32; 3],
}

/// The camera as the draw reads its world-to-view matrix (`gfx+0x10D8`
/// vtable `+0x11C`), in game space: its eye and its unit axes (view X
/// right, Y up, Z forward: the axis swap `0x4C4DA0` takes the camera's
/// forward, left and up to Z, −X and Y).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
}

/// The object (`+0x04` the two views' records).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Anger {
    pub records: [Record; 2],
}

impl Anger {
    /// `fx_anger_step`: nothing for a human player's rider. `off` (the
    /// rider driven by the interface, `C+0xAC4`, or the event kind
    /// `[[ctx+0x28]]` 1–9) zeroes the first view's strength met and ends
    /// the step. `views`: for each view, the AI's aggression toward the
    /// view's rider (`ai_aggression(me, it)`), `None` with no rider.
    pub fn step(&mut self, human: bool, off: bool, views: &[Option<i32>]) {
        if human {
            return;
        }
        for (rec, aggression) in self.records.iter_mut().zip(views) {
            let Some(now) = *aggression else { continue };
            if off {
                rec.strength = 0.0;
                return;
            }
            let before = rec.aggression;
            rec.aggression = now;
            rec.colour = COLOURS[match now {
                4.. => 0,
                3 => 1,
                2 => 2,
                _ => 3,
            }];
            let a = rec.strength;
            rec.strength = if now >= 2 {
                if a > 1.1 {
                    a - 0.100_000_01
                } else if a < 0.9 {
                    a + 0.100_000_01
                } else {
                    1.0
                }
            } else if a > 0.066_666_67 {
                a - 0.066_666_67
            } else if a < -0.066_666_67 {
                a + 0.066_666_67
            } else {
                0.0
            };
            rec.colour[0] = rec.strength * 0.8;
            let c = &mut rec.counters;
            // The first runs on a change of aggression; the second starts
            // at 4 or more while the first is idle; the third on a rise,
            // and only while the other two are idle.
            if c[0] > 0 || before != now {
                c[0] = (c[0] + 1) % 41;
            }
            if c[1] > 0 || (now >= 4 && c[0] == 0) {
                c[1] = (c[1] + 1) % 31;
            }
            if c[2] > 0 || before < now {
                if before < now {
                    c[2] = 0;
                }
                c[2] = (c[2] + 1) % 24;
                if c[0] > 0 || c[1] > 0 {
                    c[2] = 0;
                }
            }
            let [i, j, k] = c.map(|n| n as usize);
            rec.width = rec.strength * SWELL_A[0][i] * SWELL_B[0][j] * SWELL_C[0][k];
            rec.height = rec.strength * SWELL_A[1][i] * SWELL_B[1][j] * SWELL_C[1][k];
        }
    }

    /// `fx_anger_draw`: the current view's mark over the head bone's
    /// place (`Model+0x30`, the unscaled table), for an AI rider.
    pub fn draw(&self, human: bool, view: usize, head: Vec3, camera: &View) -> Option<Draw> {
        let rec = self.records.get(view)?;
        if human || rec.strength == 0.0 {
            return None;
        }
        let z = (head - camera.eye).dot(camera.forward);
        if !(0.0 < z && z < 2000.0) {
            return None;
        }
        let grow = z * 0.003;
        let fade = if z > 1500.0 { (2000.0 - z) * 0.002 } else { 1.0 };
        let base = head + camera.up * 35.0;
        let top = base + camera.up * ((rec.height + grow) * 18.0);
        let half = camera.right * ((rec.width + grow) * 9.0);
        let [a, r, g, b] = rec.colour;
        let rgba = [channel(r, 255.0), channel(g, 255.0), channel(b, 255.0), channel(a * fade, 128.0)];
        let v = |pos: Vec3, s: f32, t: f32| Vertex { pos, st: [s, t], rgba };
        let strip = vec![[v(base - half, 0.0, 1.0), v(base + half, 1.0, 1.0)], [v(top - half, 0.0, 0.0), v(top + half, 1.0, 0.0)]];
        Some(Draw { texture: TEXTURE.0, clamp: false, blend: Blend::Alpha, gequal: true, layer: 7, strips: vec![strip] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> View {
        View { eye: Vec3::ZERO, right: Vec3::new(0.0, -1.0, 0.0), up: Vec3::Z, forward: Vec3::X }
    }

    #[test]
    fn human_riders_have_none() {
        let mut a = Anger::default();
        a.step(true, false, &[Some(4)]);
        assert_eq!(a, Anger::default());
        assert!(a.draw(true, 0, Vec3::new(500.0, 0.0, 0.0), &camera()).is_none());
    }

    #[test]
    fn rises_to_full_and_falls_away() {
        let mut a = Anger::default();
        for _ in 0..10 {
            a.step(false, false, &[Some(3)]);
        }
        let rec = a.records[0];
        assert_eq!(rec.strength, 1.0);
        assert_eq!(&rec.colour[1..], &[1.0, 0.5, 0.0]);
        assert_eq!(rec.colour[0], 0.8);
        for _ in 0..20 {
            a.step(false, false, &[Some(1)]);
        }
        let rec = a.records[0];
        assert_eq!(rec.strength, 0.0);
        assert_eq!(&rec.colour[1..], &[1.0, 1.0, 1.0]);
        assert!(a.draw(false, 0, Vec3::new(500.0, 0.0, 0.0), &camera()).is_none());
    }

    #[test]
    fn a_change_swells_through_the_first_table() {
        let mut a = Anger::default();
        a.step(false, false, &[Some(2)]);
        // The change starts the first counter; the rise's third is cut.
        assert_eq!(a.records[0].counters, [1, 0, 0]);
        for _ in 0..40 {
            a.step(false, false, &[Some(2)]);
        }
        assert_eq!(a.records[0].counters, [0, 0, 0]);
        assert_eq!(a.records[0].width, 1.0);
    }

    #[test]
    fn red_anger_flickers_on() {
        let mut a = Anger::default();
        a.step(false, false, &[Some(4)]);
        for _ in 0..40 {
            a.step(false, false, &[Some(4)]);
        }
        // The first counter has wrapped, so the second starts.
        assert_eq!(a.records[0].counters, [0, 1, 0]);
    }

    #[test]
    fn off_zeroes_the_strength() {
        let mut a = Anger::default();
        for _ in 0..5 {
            a.step(false, false, &[Some(4)]);
        }
        a.step(false, true, &[Some(4)]);
        assert_eq!(a.records[0].strength, 0.0);
    }

    #[test]
    fn the_mark_stands_over_the_head() {
        let mut a = Anger::default();
        for _ in 0..50 {
            a.step(false, false, &[Some(4)]);
        }
        let rec = a.records[0];
        let head = Vec3::new(1000.0, 0.0, 100.0);
        let d = a.draw(false, 0, head, &camera()).unwrap();
        assert_eq!((d.texture, d.layer, d.blend), (23, 7, Blend::Alpha));
        let s = &d.strips[0];
        let grow = 1000.0 * 0.003;
        assert_eq!(s[0][0].pos.z, 135.0);
        assert!((s[1][0].pos.z - (135.0 + (rec.height + grow) * 18.0)).abs() < 1e-3);
        assert!((s[0][1].pos.y + (rec.width + grow) * 9.0).abs() < 1e-3);
        // Red, alpha 0.8 of 128.
        assert_eq!(s[0][0].rgba, [255, 0, 0, 102]);
        // Beyond 2000 cm, or behind, none.
        assert!(a.draw(false, 0, Vec3::new(2100.0, 0.0, 0.0), &camera()).is_none());
        assert!(a.draw(false, 0, Vec3::new(-10.0, 0.0, 0.0), &camera()).is_none());
        // Faded over the last 500 cm.
        let far = a.draw(false, 0, Vec3::new(1750.0, 0.0, 0.0), &camera()).unwrap();
        assert_eq!(far.strips[0][0][0].rgba[3], 51);
    }
}
