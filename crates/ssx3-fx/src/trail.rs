//! The board's track in the snow (`BoardTrailVertices`, machine `+0x520`;
//! `docs/code/effects.md`, *The board's track*): a ring of 54 cross-sections
//! of six points each, laid behind the board while it rides snow, and the
//! ranges the renderer draws of it.
//!
//! The six strips, by their index in the object (`+0x10`–`+0x24`), lie
//! across the track in the order 2, 0, 3, 4, 1, 5 ([`ACROSS`]): an outer foot,
//! a raised crest, the groove's edge at the board's edge, the other groove
//! edge, crest and foot. The renderer draws the five faces between
//! neighbours ([`FACES`]) textured with `btrl`, whose u runs across them
//! ([`U`]).

use glam::Vec3;

/// Cross-sections in the ring (`fx_trail_init`: 0xA20 bytes a strip).
pub const SECTIONS: usize = 54;
/// Strips: points per cross-section.
pub const STRIPS: usize = 6;
/// The strips across the track, from the side the board's extreme corner
/// lies on (`fx_trail_step`).
pub const ACROSS: [usize; STRIPS] = [2, 0, 3, 4, 1, 5];
/// The faces the renderer draws, as strip pairs in its order (`0x3869C8`).
pub const FACES: [(usize, usize); 5] = [(2, 0), (0, 3), (3, 4), (4, 1), (1, 5)];
/// The footprint the renderer marks first: between the crests (`0x3869C8`'s
/// first passes).
pub const FOOTPRINT: (usize, usize) = (0, 1);
/// Each strip's texture u (`fx_trail_reset`: Inner U 0.25, Outer U 0, Base
/// U 0.375, mirrored for the other side; gp+0x14D8–0x14E0).
pub const U: [f32; STRIPS] = [0.25, 0.75, 0.0, 0.375, 0.625, 1.0];

/// The trail's numbers (the debug menu's Board Trail page, gp+0x14A8–0x14F0).
pub mod tuning {
    /// Inner Width Scale: a crest lies this × its jitter outside the edge.
    pub const INNER_WIDTH: f32 = 5.0;
    /// Outer Width Scale: a foot lies this × (the board's depth + 10)
    /// outside the edge.
    pub const OUTER_WIDTH: f32 = 2.9;
    /// Height Scale and Depth to Height Scale: the crests stand 9 − 0.2 ×
    /// the snow's depth above the ground.
    pub const HEIGHT: f32 = 9.0;
    pub const DEPTH_TO_HEIGHT: f32 = 0.2;
    /// Inner Position Jitter: each section's crest widths are 1 + 3r.
    pub const JITTER: f32 = 3.0;
    /// Num Fade Segments: the oldest 16 sections fade in.
    pub const FADE_SECTIONS: u32 = 16;
    /// The board's half length and half width (`fx_trail_step`: 87.5, 17.5,
    /// in the board bone's axes, which carry the model's scale).
    pub const HALF_LENGTH: f32 = 87.5;
    pub const HALF_WIDTH: f32 = 17.5;
    /// A press pulls one end in by its sign × 175, held to ±140.
    pub const PRESS_REACH: f32 = 175.0;
    pub const PRESS_PULL: f32 = 140.0;
    /// `fx_trail_section_due`: a section every 110 cm (30 for a rider
    /// driven by its interface), or when the travel turns past cos 0.999.
    pub const SECTION_STEP: f32 = 110.0;
    pub const SECTION_STEP_INTERFACE: f32 = 30.0;
    pub const SECTION_TURN: f32 = 0.999;
}

/// The depth a surface presses the board into (`fx_trail_on_snow`, Packed,
/// Loose, Powder and Deep Powder Depth Scale), or `None` for no track:
/// surfaces 0, 5, 6 and 12 packed (5), 1 loose (0), 2 and 13 powder (−20),
/// 3 deep powder (−40).
pub fn snow_depth(surface: u16) -> Option<f32> {
    match surface {
        0 | 5 | 6 | 12 => Some(5.0),
        1 => Some(0.0),
        2 | 13 => Some(-20.0),
        3 => Some(-40.0),
        _ => None,
    }
}

/// The effects' random numbers (gp+0xA24 at `0x4A3494`): a float in [1, 2)
/// whose bits step as bits × 0x18FCD + 0xE9507C, the mantissa kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FxRand(pub u32);

impl Default for FxRand {
    /// The word on the disc, `0x047CCB19`.
    fn default() -> Self {
        FxRand(0x047C_CB19)
    }
}

impl FxRand {
    pub(crate) fn step(bits: u32) -> u32 {
        bits.wrapping_mul(0x18FCD).wrapping_add(0xE9_507C) & 0x7F_FFFF | 0x3F80_0000
    }
}

/// One point of a cross-section: its place (cm) and colour (R, G, B, A, the
/// GS's 0–255 with 128 as 1.0).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub pos: Vec3,
    pub rgba: [u8; 4],
}

/// What the step reads of its rider each tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    /// The board marks the snow (`fx_trail_on_snow` `0x2E8510`): in physics
    /// mode 0, or in mode 2 (the tumble) while its object's in-the-air flag
    /// (machine `+0x30` → `+0x00`) is clear. (The skate's test, anim 0x16 on
    /// layer 2 past its marker 0 and not its marker 1, never holds in a
    /// race: its clip, 64 of `basic.afl`, has no markers.)
    pub marking: bool,
    /// The surface type under the board (`Rider+0x438`).
    pub surface: u16,
    /// Tumbling (physics mode 2): the extreme corners are drawn in to 0.75
    /// of their side offsets.
    pub tumbling: bool,
    /// The four points the track is laid from (cm, [`Input::board_corners`]
    /// riding, [`Input::tumble_corners`] tumbling).
    pub corners: [Vec3; 4],
    /// The velocity (`Rider+0x1E0`), the ground normal (`+0x370`), the
    /// ground hit (`+0x460`) and the board's height above it (`+0x454`,
    /// negative pressed in).
    pub velocity: Vec3,
    pub normal: Vec3,
    pub ground: Vec3,
    pub height: f32,
    /// The ground colour (the rider's view record `+0x28`: A, R, G, B, 0–1).
    pub colour: [f32; 4],
    /// Driven by a cinematic, its `+0xAD0` clear and `+0xAFC` set
    /// (`ssx3_race::nis::Interface::marks`): a section every 30 cm.
    pub interface: bool,
}

impl Input {
    /// Which end a press pulls in (`fx_trail_step`): none without a press
    /// (`Rider+0x330` clear); with one, −1 (the +X end) while layer 2 plays
    /// one of the nose's anims 0x17–0x1E, else 1 (the −X end), both turned
    /// round by the stance flag (`+0x320`).
    pub fn press_end(pressing: bool, layer2_anim: u16, stance: bool) -> f32 {
        if !pressing {
            return 0.0;
        }
        let nose = layer2_anim.wrapping_sub(0x17) < 8;
        if nose == stance { 1.0 } else { -1.0 }
    }

    /// Riding (physics mode 0, `fx_trail_step`): the board bone's place `p`
    /// (`Rider+0x8A4` in the second bone table, `+0x780` → `+0x34`) ± its X
    /// row × 87.5 ± its Z row × 17.5, the rows carrying the model's scale:
    /// (+X, +Z), (+X, −Z), (−X, +Z), (−X, −Z). A press ([`Self::press_end`])
    /// moves one end along X by its sign × 175, held to ±140: the −X end
    /// for a positive sign, the +X end for a negative.
    pub fn board_corners(p: Vec3, x: Vec3, z: Vec3, press_end: f32) -> [Vec3; 4] {
        let xs = x * tuning::HALF_LENGTH;
        let zs = z * tuning::HALF_WIDTH;
        let mut minus = p - xs;
        let mut plus = p + xs;
        if press_end > 0.0 {
            minus += x * (press_end * tuning::PRESS_REACH).min(tuning::PRESS_PULL);
        } else if press_end < 0.0 {
            plus += x * (press_end * tuning::PRESS_REACH).max(-tuning::PRESS_PULL);
        }
        [plus + zs, plus - zs, minus + zs, minus - zs]
    }

    /// Tumbling (physics mode 2, `fx_trail_step`): the left and right
    /// hands' places (`Rider+0x8B0`, `+0x8B8`), then the board's −X end
    /// ± Z × 17.5 as [`Self::board_corners`] makes it (no press); with the
    /// board lost (`Rider+0x150`) the left and right feet's places
    /// (`+0x918`, `+0x8E8`) instead.
    pub fn tumble_corners(hands: [Vec3; 2], feet: Option<[Vec3; 2]>, p: Vec3, x: Vec3, z: Vec3) -> [Vec3; 4] {
        let [a, b] = feet.unwrap_or_else(|| {
            let end = p - x * tuning::HALF_LENGTH;
            let zs = z * tuning::HALF_WIDTH;
            [end + zs, end - zs]
        });
        [hands[0], hands[1], a, b]
    }
}

/// The step's state (`fx_trail_reset` `0x2E8288`).
#[derive(Debug, Clone, PartialEq)]
pub struct Trail {
    /// Each strip's ring of points.
    pub strips: [[Point; SECTIONS]; STRIPS],
    /// The newest section (`+0x8C`) and how many are laid (`+0x90`).
    pub head: usize,
    pub count: usize,
    /// 0 stopped, 1 just started, 2 laying (`+0x94`).
    state: u8,
    /// The two crests' widths for the section being laid (`+0x04`, `+0x08`).
    widths: [f32; 2],
    /// The travel last tick (`+0xC0`), the side the last section was laid
    /// with (`+0xD0`), the ground where it was laid (`+0xB0`), and the
    /// ticks before another (`+0xE0`).
    last_travel: Vec3,
    last_side: Vec3,
    last_ground: Vec3,
    cooldown: i32,
}

impl Default for Trail {
    /// `fx_trail_reset`: nothing laid, state 2, widths 1, the last travel
    /// (0, 0, 0) and side (1, 0, 0) (`0x4FEB30`, `0x4FEB20`).
    fn default() -> Self {
        Trail {
            strips: [[Point::default(); SECTIONS]; STRIPS],
            head: 0,
            count: 0,
            state: 2,
            widths: [1.0, 1.0],
            last_travel: Vec3::ZERO,
            last_side: Vec3::X,
            last_ground: Vec3::ZERO,
            cooldown: 0,
        }
    }
}

/// The colour as the step stores it: each channel × 255, held to 0–255 and
/// truncated; the record's A, R, G, B into R, G, B, A.
fn rgba(c: [f32; 4]) -> [u8; 4] {
    let b = |v: f32| (v * 255.0).clamp(0.0, 255.0) as u8;
    [b(c[1]), b(c[2]), b(c[3]), b(c[0])]
}

/// The point projected onto the ground plane through `g` along `n`.
fn onto_ground(p: Vec3, g: Vec3, n: Vec3) -> Vec3 {
    p - n * n.dot(p - g)
}

impl Trail {
    fn set(&mut self, strip: usize, section: usize, pos: Vec3) {
        self.strips[strip][section].pos = pos;
    }

    fn pos(&self, strip: usize, section: usize) -> Vec3 {
        self.strips[strip][section].pos
    }

    /// `fx_trail_step` (`0x2E8660`), the riders' tick phase 11.
    pub fn step(&mut self, input: &Input, rand: &mut FxRand) {
        let depth = if input.marking { snow_depth(input.surface) } else { None };
        let mut cur = (self.head + SECTIONS - 1) % SECTIONS;
        let Some(depth) = depth else {
            self.stop(cur);
            return;
        };
        if self.state == 0 {
            self.head = (self.head + 3) % SECTIONS;
            cur = (self.head + SECTIONS - 1) % SECTIONS;
        }
        let level = tuning::HEIGHT - depth * tuning::DEPTH_TO_HEIGHT;
        let (n, g) = (input.normal, input.ground);

        // The travel along the ground and the side across it, kept on the
        // side the last section was laid with.
        let speed = input.velocity.length();
        let v = if speed < 0.01 { self.last_travel } else { input.velocity / speed };
        let d = (v - n * v.dot(n)).normalize_or_zero();
        let mut s = d.cross(n);
        if s.dot(self.last_side) < 0.0 {
            s = -s;
        }

        // The corners furthest out on each side, onto the ground.
        let [c0, c1, c2, c3] = input.corners;
        let (f9, f11, f10, f16) = ((c0 - g).dot(s), (c1 - g).dot(s), (c2 - g).dot(s), (c3 - g).dot(s));
        let outer = if f11 > f9 && f11 > f16 && f11 > f10 {
            c1
        } else if f9 > f11 && f9 > f16 && f9 > f10 {
            c0
        } else if f11 < f16 && f9 < f16 && f10 < f16 {
            c3
        } else {
            c2
        };
        let inner = if f11 < f9 && f11 < f16 && f11 < f10 {
            c1
        } else if f9 < f11 && f9 < f16 && f9 < f10 {
            c0
        } else if f16 < f11 && f16 < f9 && f16 < f10 {
            c3
        } else {
            c2
        };
        let mut outer = onto_ground(outer, g, n);
        let mut inner = onto_ground(inner, g, n);
        let (a, b) = (outer - g, inner - g);
        let (a_along, b_along, a_side, b_side) = (a.dot(d), b.dot(d), a.dot(s), b.dot(s));
        if input.tumbling {
            outer = g + s * (a_side * 0.75);
            inner = g + s * (b_side * 0.75);
        }
        let head = self.head;
        for k in [2, 0, 3] {
            self.set(k, head, outer);
        }
        for k in [4, 1, 5] {
            self.set(k, head, inner);
        }

        // How far the track's centre slides along the travel: by the
        // board's angle to it (most at 45°), less at walking speed.
        let (along, across) = (a_along.abs(), a_side.abs());
        let angle = if across == 0.0 {
            if along != 0.0 { std::f32::consts::FRAC_PI_2 } else { 0.0 }
        } else {
            (along / across).atan()
        };
        let mut slide = if angle > std::f32::consts::FRAC_PI_4 { (2.0 - angle * 1.273_239_4).clamp(0.0, 1.0) } else { (angle * 1.273_239_4).clamp(0.0, 1.0) };
        if speed * 0.003_600_000_2 <= 1.0 {
            slide = slide * speed * 0.003_600_000_2;
        }
        let centre = g + d * (slide * a_along.min(b_along));
        let edge_out = centre + s * a_side;
        let edge_in = centre + s * b_side;
        let towards = (edge_in - edge_out).normalize_or_zero();
        let crest = towards * tuning::INNER_WIDTH;
        let sink = input.height.min(0.0);
        let foot = towards * (tuning::OUTER_WIDTH * (sink.abs() + 10.0));
        let lift = n * level;
        let press = n * sink;
        self.set(2, cur, edge_out - foot + press + press);
        self.set(0, cur, edge_out - crest * self.widths[0] + lift);
        self.set(3, cur, edge_out + press);
        self.set(4, cur, edge_in + press);
        self.set(1, cur, edge_in + crest * self.widths[1] + lift);
        self.set(5, cur, edge_in + foot + press + press);

        // The colour, on this section and the head.
        let colour = rgba(input.colour);
        for k in 0..STRIPS {
            self.strips[k][cur].rgba = colour;
            self.strips[k][head].rgba = colour;
        }

        // A head that fell behind this section folds onto it.
        let ahead_out = (self.pos(0, head) - self.pos(0, cur)).dot(d);
        let ahead_in = (self.pos(1, head) - self.pos(1, cur)).dot(d);
        match (ahead_out >= 0.0, ahead_in >= 0.0) {
            (true, true) => {}
            (true, false) => {
                let p = self.pos(0, head);
                for k in [4, 5, 1] {
                    self.set(k, head, p);
                }
            }
            (false, false) => {
                let p = self.pos(0, cur) + d * 5.0;
                for k in [3, 2, 0] {
                    self.set(k, head, p);
                }
                let p = self.pos(1, cur) + d * 5.0;
                for k in [4, 5, 1] {
                    self.set(k, head, p);
                }
            }
            (false, true) => {
                let p = self.pos(1, head);
                for k in [3, 2, 0] {
                    self.set(k, head, p);
                }
            }
        }

        // Starting: the section before collapses onto the inner crest and
        // both start clear, this one pinched to its crests.
        if self.state == 0 {
            let prev = (cur + SECTIONS - 1) % SECTIONS;
            let p = self.strips[1][cur];
            for k in 0..STRIPS {
                self.strips[k][prev].pos = p.pos;
                self.strips[k][prev].rgba = [p.rgba[0], p.rgba[1], p.rgba[2], 0];
                self.strips[k][cur].rgba[3] = 0;
            }
            let (o, i) = (self.pos(0, cur), self.pos(1, cur));
            for k in [3, 2] {
                self.set(k, cur, o);
            }
            for k in [4, 5] {
                self.set(k, cur, i);
            }
            self.count = (self.count + 3).min(SECTIONS);
            self.state = 1;
        }

        if self.section_due(d.dot(self.last_travel), g, input.interface) {
            self.last_side = s;
            let r1 = FxRand::step(rand.0);
            rand.0 = FxRand::step(r1);
            self.widths = [tuning::JITTER * (f32::from_bits(r1) - 1.0) + 1.0, tuning::JITTER * (f32::from_bits(rand.0) - 1.0) + 1.0];
            let old = self.head;
            self.head = (old + 1) % SECTIONS;
            self.count = (self.count + 1).min(SECTIONS);
            for strip in &mut self.strips {
                strip[self.head] = strip[old];
            }
            self.state = 2;
        }
        self.last_travel = d;
    }

    /// `fx_trail_section_due` (`0x2E8418`): a new section when the ground
    /// has moved 110 cm since the last, or the travel turned (its cosine
    /// with the last below 0.999), at once after a start (then two ticks'
    /// wait); the ground is then kept. A rider driven by its interface
    /// (`+0xAC4`, `+0xAD0` clear, `+0xAFC` set) every 30 cm.
    fn section_due(&mut self, turn: f32, ground: Vec3, interface: bool) -> bool {
        let step = if interface { tuning::SECTION_STEP_INTERFACE } else { tuning::SECTION_STEP };
        if self.cooldown >= 1 {
            self.cooldown -= 1;
            return false;
        }
        if self.state == 1 {
            self.cooldown = 2;
        } else if (ground - self.last_ground).length() < step && turn >= tuning::SECTION_TURN {
            return false;
        }
        self.last_ground = ground;
        true
    }

    /// Off the snow: a track just started is taken back (three sections);
    /// one being laid ends, its last section pinched to its crests (its inner
    /// crest clear) and the head on the inner crest, clear.
    fn stop(&mut self, cur: usize) {
        match self.state {
            0 => return,
            1 => {
                self.head = (self.head + SECTIONS - 3) % SECTIONS;
                self.count = self.count.saturating_sub(3);
            }
            _ => {
                let (o, i) = (self.pos(0, cur), self.pos(1, cur));
                for k in [3, 2] {
                    self.set(k, cur, o);
                }
                for k in [4, 5] {
                    self.set(k, cur, i);
                }
                let p = self.strips[1][cur];
                let head = self.head;
                for k in 0..STRIPS {
                    self.strips[k][head].pos = p.pos;
                    self.strips[k][head].rgba = [p.rgba[0], p.rgba[1], p.rgba[2], 0];
                }
                // Of this section only the inner crest goes clear (the
                // loop clears strip 1's alpha each time round).
                self.strips[1][cur].rgba[3] = 0;
            }
        }
        self.state = 0;
    }

    /// The sections `fx_trails_draw` (`0x2EA260`) hands the renderer: from
    /// `count` − 3 behind the head up to it, at most the newest 48; `None`
    /// with fewer than two.
    pub fn drawn(&self) -> Option<(usize, usize)> {
        if self.count <= 1 {
            return None;
        }
        let mut n = self.count - 2;
        let mut start = self.head + 57 - self.count;
        if self.count > 50 {
            start += self.count - 50;
            n -= self.count - 50;
        }
        (n > 1).then_some((start % SECTIONS, n))
    }

    /// Strip `strip`'s points as drawn: the `n` sections from `start`, each
    /// with its v (the ring slot's parity, `fx_trail_reset`) and its alpha
    /// faded in over the oldest 16 (the kind-3 program's routine 1857: A ×
    /// clamp(k / 16, 0, 1), truncated; `0x387A10` uploads at most 36 a batch).
    pub fn points(&self, strip: usize, start: usize, n: usize) -> impl Iterator<Item = (Point, f32)> + '_ {
        let step = 1.0 / tuning::FADE_SECTIONS as f32;
        (0..n).map(move |k| {
            let slot = (start + k) % SECTIONS;
            let mut p = self.strips[strip][slot];
            let fade = (k as f32 * step).clamp(0.0, 1.0);
            p.rgba[3] = (f32::from(p.rgba[3]) * fade) as u8;
            (p, (slot & 1) as f32)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn riding(at: Vec3) -> Input {
        Input {
            marking: true,
            surface: 0,
            tumbling: false,
            // A board a little across its travel (exactly along it, the
            // extreme corners tie and the game's choice pinches the track).
            corners: Input::board_corners(at, Vec3::new(0.2, 1.0, 0.0).normalize(), Vec3::new(1.0, -0.2, 0.0).normalize(), 0.0),
            velocity: Vec3::new(0.0, 1500.0, 0.0),
            normal: Vec3::Z,
            ground: at,
            height: -2.0,
            colour: [0.5, 0.5, 0.5, 0.5],
            interface: false,
        }
    }

    #[test]
    fn a_press_pulls_in_the_end_its_anim_and_stance_name() {
        // Not pressing: no pull, whatever plays.
        assert_eq!(Input::press_end(false, 0x1C, false), 0.0);
        // The nose's anims (0x17–0x1E) pull the +X end, the tail's the −X
        // end; the stance flag turns both round.
        assert_eq!(Input::press_end(true, 0x17, false), -1.0);
        assert_eq!(Input::press_end(true, 0x1E, false), -1.0);
        assert_eq!(Input::press_end(true, 0x1F, false), 1.0);
        assert_eq!(Input::press_end(true, 0x16, false), 1.0);
        assert_eq!(Input::press_end(true, 0x1C, true), 1.0);
        assert_eq!(Input::press_end(true, 0x24, true), -1.0);

        // A board bone at the origin, its rows at the model's scale 0.85.
        let (x, z) = (Vec3::X * 0.85, Vec3::Y * 0.85);
        let flat = Input::board_corners(Vec3::ZERO, x, z, 0.0);
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        assert!(close(flat[0], Vec3::new(74.375, 14.875, 0.0)));
        assert!(close(flat[3], Vec3::new(-74.375, -14.875, 0.0)));
        // Pulled in by 140 × the scale, the −X end past the middle.
        let tail = Input::board_corners(Vec3::ZERO, x, z, 1.0);
        assert!(close(tail[2], Vec3::new(44.625, 14.875, 0.0)) && close(tail[0], flat[0]));
        let nose = Input::board_corners(Vec3::ZERO, x, z, -1.0);
        assert!(close(nose[1], Vec3::new(-44.625, -14.875, 0.0)) && close(nose[3], flat[3]));
    }

    #[test]
    fn a_tumble_lays_its_track_from_the_hands_and_the_tail() {
        let hands = [Vec3::new(10.0, 50.0, 0.0), Vec3::new(-10.0, 50.0, 0.0)];
        let c = Input::tumble_corners(hands, None, Vec3::ZERO, Vec3::Y, Vec3::X);
        assert_eq!(c, [hands[0], hands[1], Vec3::new(17.5, -87.5, 0.0), Vec3::new(-17.5, -87.5, 0.0)]);
        // The board lost, the feet.
        let feet = [Vec3::new(5.0, 0.0, 0.0), Vec3::new(-5.0, 0.0, 0.0)];
        assert_eq!(Input::tumble_corners(hands, Some(feet), Vec3::ZERO, Vec3::Y, Vec3::X), [hands[0], hands[1], feet[0], feet[1]]);
        // Tumbling on packed snow, the track is laid between the corners
        // furthest out, drawn in to 0.75 of their reach across it.
        let mut t = Trail::default();
        let mut rand = FxRand::default();
        let mut input = riding(Vec3::ZERO);
        input.tumbling = true;
        input.corners = Input::tumble_corners([Vec3::new(40.0, 0.0, 0.0), Vec3::new(-30.0, 0.0, 0.0)], None, Vec3::ZERO, Vec3::Y, Vec3::X);
        t.step(&input, &mut rand);
        let xs: Vec<f32> = [2, 4].iter().map(|&k| t.strips[k][t.head].pos.x).collect();
        assert!((xs[0].abs() - 30.0).abs() < 1e-3 && (xs[1].abs() - 22.5).abs() < 1e-3, "{xs:?}");
    }

    #[test]
    fn the_effects_generator_steps_the_mantissa() {
        let r = FxRand::step(0x047C_CB19);
        let f = f32::from_bits(r);
        assert!((1.0..2.0).contains(&f));
        assert_eq!(r, 0x047C_CB19u32.wrapping_mul(0x18FCD).wrapping_add(0xE9_507C) & 0x7F_FFFF | 0x3F80_0000);
    }

    #[test]
    fn a_straight_run_lays_a_section_every_110_cm() {
        let mut t = Trail::default();
        let mut rand = FxRand::default();
        // Riding straight up Y at 1500 cm/s, 25 cm a tick.
        for i in 0..60 {
            t.step(&riding(Vec3::new(0.0, 25.0 * i as f32, 0.0)), &mut rand);
        }
        // The start lays four sections at once, then one per 110 cm (every
        // fifth tick here, the first two waited out).
        assert!(t.count > 10 && t.count < 20, "{}", t.count);
        let (start, n) = t.drawn().unwrap();
        assert_eq!(n, t.count - 2);
        assert_eq!((start + n - 1) % SECTIONS, t.head);
        // Across a section: feet outside the crests outside the groove.
        let s = (t.head + SECTIONS - 3) % SECTIONS;
        let xs: Vec<f32> = ACROSS.iter().map(|&k| t.strips[k][s].pos.x).collect();
        assert!(xs.windows(2).all(|w| w[0] > w[1]) || xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
        let span = (xs[0] - xs[5]).abs();
        assert!(span > 2.0 * 17.5, "{xs:?}");
        // The crests stand 8 cm up on packed snow, the groove 2 cm down.
        assert!((t.strips[0][s].pos.z - 8.0).abs() < 1e-3);
        assert!((t.strips[3][s].pos.z + 2.0).abs() < 1e-3);
        assert!((t.strips[2][s].pos.z + 4.0).abs() < 1e-3);
    }

    #[test]
    fn leaving_the_snow_ends_the_track() {
        let mut t = Trail::default();
        let mut rand = FxRand::default();
        for i in 0..30 {
            t.step(&riding(Vec3::new(0.0, 25.0 * i as f32, 0.0)), &mut rand);
        }
        let count = t.count;
        let mut off = riding(Vec3::new(0.0, 750.0, 0.0));
        off.surface = 7;
        t.step(&off, &mut rand);
        assert_eq!(t.count, count);
        assert_eq!(t.strips[3][t.head].rgba[3], 0);
        // Back on: three more sections at once.
        t.step(&riding(Vec3::new(0.0, 775.0, 0.0)), &mut rand);
        assert!(t.count >= count + 3);
    }

    #[test]
    fn the_tail_fades_in_over_sixteen_sections() {
        let mut t = Trail::default();
        let mut rand = FxRand::default();
        for i in 0..400 {
            t.step(&riding(Vec3::new(0.0, 25.0 * i as f32, 0.0)), &mut rand);
        }
        let (start, n) = t.drawn().unwrap();
        assert_eq!(n, 48);
        let alphas: Vec<u8> = t.points(3, start, n).map(|(p, _)| p.rgba[3]).collect();
        assert_eq!(alphas[0], 0);
        assert_eq!(alphas[8], (127.0 * 0.5) as u8);
        assert_eq!(alphas[16], 127);
        assert_eq!(snow_depth(4), None);
    }
}
