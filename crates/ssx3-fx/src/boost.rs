//! The boost ribbons (`cSpeedBoostStreamerFX`, the rider machine's
//! `+0x610`; `docs/code/effects.md`, *Boost ribbons*): while boosting on
//! the ground, a ribbon from each hand that streams back as the rider moves,
//! and a ribbon along the ground under the board, coloured by the trick
//! level, added onto the frame.

use crate::ribbon::{Blend, Bones, Draw, Strip, Vertex, channel};
use glam::Vec3;

/// The hands' ring (20 entries, `cSpeedBoostStreamerFX`, 0x280 bytes) and
/// the board's (30).
const HANDS: usize = 20;
const BOARD: usize = 30;

/// What the ribbons read of their rider each tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Input {
    /// Physics mode 1, the air (`rider_physics_mode`).
    pub air: bool,
    /// The boost (`C+0x2FC`) and a speed boost's time left (`+0x2E8`).
    pub boost: f32,
    pub speed_boost: f32,
    /// The trick level (`+0x2F4`).
    pub level: u8,
    /// The velocity (`+0x1E0`), the frame's side (`+0x1A0`), the root's
    /// place (`+0x110`), the ground normal (`+0x370`) and the ground point
    /// (`+0x460`).
    pub velocity: Vec3,
    pub side: Vec3,
    pub pos: Vec3,
    pub normal: Vec3,
    pub ground: Vec3,
    /// A board press (`+0x330`) and the anim on the rider's layer 2.
    pub press: bool,
    pub press_anim: u16,
    /// The stance flag (`+0x320`).
    pub stance: bool,
    pub bones: Bones,
}

/// An entry of the board's ring (0x1C bytes): the distance from the entry
/// before it (the newer) and its two points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Section {
    dist: f32,
    a: Vec3,
    b: Vec3,
}

/// The ribbons (`fx_boost_streamer_init`, its reset `0x2E6368`).
#[derive(Debug, Clone, PartialEq)]
pub struct BoostRibbons {
    /// The length (cm), alpha, width (cm) and texture scroll (`+0x04`–`+0x10`).
    length: f32,
    alpha: f32,
    width: f32,
    scroll: f32,
    /// The board's ring: how many (`+0x14`), their total length (`+0x18`),
    /// where the rider was (`+0x20`), the newest (`+0x30`), the travel's
    /// side as last turned (`+0x40`) and the entries (`+0x50`).
    sections: usize,
    total: f32,
    last: Vec3,
    newest: usize,
    travel_side: Vec3,
    board: [Section; BOARD],
    /// The texture (`+0x398`, 57–61).
    texture: u8,
    /// The hands' ring: the head (`+0x39C`), how many (`+0x3A0`), the most
    /// (`+0x3A4`), in the air last tick (`+0x3A8`) and the entries (`+0x3AC`).
    head: usize,
    count: usize,
    most: usize,
    was_air: bool,
    hands: [[Vec3; 2]; HANDS],
}

impl BoostRibbons {
    /// A reset streamer: a player's (`C+0x870` ≥ 0) hands' ring holds 20,
    /// an AI rider's 18.
    pub fn new(player: bool) -> Self {
        BoostRibbons {
            length: 0.0,
            alpha: 0.0,
            width: 0.0,
            scroll: 0.0,
            sections: 0,
            total: 0.0,
            last: Vec3::ZERO,
            newest: 0,
            travel_side: Vec3::X,
            board: [Section::default(); BOARD],
            texture: 57,
            head: 0,
            count: 0,
            most: if player { 20 } else { 18 },
            was_air: false,
            hands: [[Vec3::ZERO; 2]; HANDS],
        }
    }

    /// The texture by the trick level (`fx_boost_streamer_step`): level 11
    /// `prbn`, a speed boost `brbn`, levels 0–4 `yrbn`, 5–9 `orbn`, 10
    /// `rrbn`; and its scroll rate.
    fn texture(level: u8, speed_boost: f32) -> (u8, f32) {
        if level == 11 {
            (61, 0.01)
        } else if speed_boost > 0.01 {
            (60, 0.01)
        } else if level < 10 {
            if level > 4 { (58, 0.005) } else { (57, 0.002) }
        } else {
            (59, 0.01)
        }
    }

    /// `fx_boost_streamer_step` (`0x2E63E0`, riders' tick phase 11).
    pub fn step(&mut self, input: &Input) {
        let on = !input.air && (input.boost > 0.0 || input.speed_boost > 0.0);
        // Landing empties both rings.
        if self.was_air && !input.air {
            self.count = 0;
            self.total = 0.0;
            self.sections = 0;
        }
        self.was_air = input.air;
        let (texture, rate) = Self::texture(input.level, input.speed_boost);
        self.texture = texture;
        let speed = input.velocity.length();
        if on {
            let w = input.boost.max(input.speed_boost).clamp(0.0, 1.0);
            self.length = (w * 400.0 + 400.0) * (speed / 3_333.333_5);
            self.width = if input.level == 11 { 50.0 } else { w * 9.0 + 6.0 };
            self.alpha = 1.0;
        } else {
            self.length *= 0.95;
            self.alpha *= 0.95;
            self.width *= 0.95;
        }
        // "Enable Speed Boost Streamers" (gp+0x1628, on).
        let side = input.side;
        if on {
            // On, the ring advances, the head copied, and every entry's
            // points spread 1.4 cm apart along the side.
            let old = self.head;
            self.head = (self.head + 1) % HANDS;
            if self.count < self.most {
                self.count += 1;
            }
            self.hands[self.head] = self.hands[old];
            let spread = side * 1.4;
            for e in self.hands.iter_mut() {
                e[0] -= spread;
                e[1] += spread;
            }
        } else {
            self.count = self.count.saturating_sub(1);
        }
        if self.count > 0 {
            // The head from the hands, 0.7 of the hips' place taken off (the
            // draw adds the hips' then), the hand less along the side first.
            let b = &input.bones;
            let hips = b.hips * 0.7;
            let [first, second] = b.hands;
            self.hands[self.head] = if first.dot(side) < second.dot(side) { [first - hips, second - hips] } else { [second - hips, first - hips] };
            self.scroll -= rate * speed * 0.016_666_668;
            if self.scroll < 0.0 {
                self.scroll += 1.0;
            }
            if self.scroll > 1.0 {
                self.scroll -= 1.0;
            }
        }
        self.lay_board(input, speed);
    }

    /// The board's ring (`0x2E6930`): while there is length, each tick a
    /// new section (when moving) across the board's corners, put 10 cm over
    /// the ground plane; then the oldest go while the ring is longer than
    /// the length (three kept above a length of 1).
    fn lay_board(&mut self, input: &Input, speed: f32) {
        if (self.length > 0.0 || self.total > 0.0) && speed > 0.0 {
            if self.sections == BOARD {
                self.total -= self.board[(self.newest + BOARD - 1) % BOARD].dist;
            } else {
                self.sections += 1;
            }
            self.newest = (self.newest + BOARD - 1) % BOARD;
            let b = &input.bones;
            let x = if input.stance { -b.board_x } else { b.board_x };
            let (p, z) = (b.board, b.board_z);
            let moved = if self.sections < 2 { 0.0 } else { (input.pos - self.last).length() };
            self.last = input.pos;
            self.board[self.newest].dist = 0.0;
            self.board[(self.newest + 1) % BOARD].dist = moved;
            self.total += moved;
            // The corners, the nose's (+X) first; a press pulls the other
            // end's onto the pressed one's (the nose with anims 0x17–0x1C,
            // 0x25, 0x26 on layer 2, else the tail).
            let mut c = [p + x * 75.0 - z * 17.5, p + x * 75.0 + z * 17.5, p - x * 75.0 - z * 17.5, p - x * 75.0 + z * 17.5];
            if input.press {
                let nose = (0x17..0x1D).contains(&input.press_anim) || input.press_anim == 0x25 || input.press_anim == 0x26;
                if nose {
                    c[2] += x * 150.0;
                    c[3] += x * 150.0;
                } else {
                    c[0] -= x * 150.0;
                    c[1] -= x * 150.0;
                }
            }
            // The travel's side (v × n), turned to the last one's.
            let mut s = input.velocity.cross(input.normal);
            if s.dot(self.travel_side) < 0.0 {
                s = -s;
            }
            self.travel_side = s;
            let g = input.ground;
            let mut d = c.map(|c| (c - g).dot(s));
            let most = d.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            // (The PS2's 1/0 is the largest float, so all-zero stays zero.)
            let inv = if most > 0.0 { 1.0 / most } else { f32::MAX };
            d = d.map(|v| v * inv);
            let [p0, p1, p2, p3] = d;
            let onto = |c: Vec3| c - input.normal * (input.normal.dot(c - g) - 10.0);
            // The least along the side and the most, the nose's corners
            // preferred by half the spread.
            let a = if !(p1 <= p0 || p2 + 0.5 <= p0 || p3 + 0.5 <= p0) {
                c[0]
            } else if !(p0 <= p1 || p2 + 0.5 <= p1 || p3 + 0.5 <= p1) {
                c[1]
            } else if p2 < p0 && p2 < p1 && p2 < p3 {
                c[2]
            } else {
                c[3]
            };
            let b = if !(p0 < p1 || p0 < p2 - 0.5 || p0 < p3 - 0.5) {
                c[0]
            } else if !(p1 < p0 || p1 < p2 - 0.5 || p1 < p3 - 0.5) {
                c[1]
            } else if p0 <= p2 && p1 <= p2 && p3 <= p2 {
                c[2]
            } else {
                c[3]
            };
            self.board[self.newest].a = onto(a);
            self.board[self.newest].b = onto(b);
        }
        let keep = if self.length > 1.0 { 3 } else { 0 };
        while keep < self.sections && self.length < self.total {
            let idx = (self.newest + self.sections - 1) % BOARD;
            self.sections -= 1;
            self.total -= self.board[idx].dist;
        }
    }

    /// Whether [`BoostRibbons::draw`] ends with the board's strip (after
    /// the hands' two, when they have two entries or more).
    pub fn board_drawn(&self) -> bool {
        self.sections > 1
    }

    /// `fx_boost_streamer_draw` (`0x2E7738`), with "Enable SpeedBoostFX"
    /// (gp+0x164C, on): while the hands' ring holds any, the length is at
    /// least 3 and the alpha at least 0.05. Texture by the trick level,
    /// repeated, added (Cs × As + Cd) on layer 7: each hand's ribbon
    /// (`gfx_draw_strip`) its width across the side at each entry, the hips'
    /// 0.7 added back, its alpha falling off with the square of the age, T
    /// along it from the scroll; and the board's (`0x379DA0`, `0x379F70`),
    /// T and the fade by the distance along it (the distances summed in the
    /// ring's storage order, not from the newest, as the game reads them).
    pub fn draw(&self, input: &Input) -> Option<Draw> {
        if self.count == 0 || self.length < 3.0 || self.alpha < 0.05 {
            return None;
        }
        let hips = input.bones.hips * 0.7;
        let half = input.side * (self.width * 0.5);
        let n = self.count;
        let mut strips = Vec::new();
        if n >= 2 {
            let (mut left, mut right) = (Strip::new(), Strip::new());
            let inv = 1.0 / ((n - 1) * (n - 1)) as f32;
            let mut t = self.scroll;
            for k in 0..n {
                let idx = (self.head + HANDS - k) % HANDS;
                let a = (self.alpha * (1.0 - (k * k) as f32 * inv)).max(0.0);
                let rgba = [255, 255, 255, channel(a, 128.0)];
                let pair = |at: Vec3| [Vertex { pos: at - half, st: [0.0, t], rgba }, Vertex { pos: at + half, st: [1.0, t], rgba }];
                left.push(pair(self.hands[idx][0] + hips));
                right.push(pair(self.hands[idx][1] + hips));
                t += 1.0 / n as f32;
            }
            strips.push(left);
            strips.push(right);
        }
        if self.sections > 1 {
            let span = self.length.min(self.total);
            let mut along = 0.0;
            let strip = (0..self.sections)
                .map(|k| {
                    along += self.board[k].dist;
                    let f = along / span;
                    let a = (self.alpha * (1.0 - f)).clamp(0.0, 1.0);
                    let rgba = [255, 255, 255, channel(a, 128.0)];
                    let s = &self.board[(self.newest + k) % BOARD];
                    let t = self.scroll + f;
                    [Vertex { pos: s.a, st: [0.0, t], rgba }, Vertex { pos: s.b, st: [1.0, t], rgba }]
                })
                .collect();
            strips.push(strip);
        }
        Some(Draw { texture: self.texture, clamp: false, blend: Blend::Add, gequal: false, layer: 7, strips })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Boosting down a flat slope at 20 m/s, the hands out to the sides.
    fn boosting() -> Input {
        Input {
            air: false,
            boost: 1.0,
            speed_boost: 0.0,
            level: 0,
            velocity: Vec3::new(2000.0, 0.0, 0.0),
            side: Vec3::new(0.0, -1.0, 0.0),
            pos: Vec3::ZERO,
            normal: Vec3::Z,
            ground: Vec3::ZERO,
            press: false,
            press_anim: 0,
            stance: false,
            bones: Bones {
                hips: Vec3::new(0.0, 0.0, 90.0),
                hands: [Vec3::new(0.0, 40.0, 100.0), Vec3::new(0.0, -40.0, 100.0)],
                feet: [Vec3::ZERO; 2],
                // Turned a little off square to the travel (exact ties
                // fall to the last corners).
                board: Vec3::new(0.0, 0.0, 5.0),
                board_x: Vec3::new(0.1, 1.0, 0.0).normalize(),
                board_z: Vec3::new(1.0, -0.1, 0.0).normalize(),
                scale: 1.0,
            },
        }
    }

    #[test]
    fn the_texture_follows_the_trick_level() {
        assert_eq!(BoostRibbons::texture(0, 0.0), (57, 0.002));
        assert_eq!(BoostRibbons::texture(5, 0.0), (58, 0.005));
        assert_eq!(BoostRibbons::texture(10, 0.0), (59, 0.01));
        assert_eq!(BoostRibbons::texture(3, 0.5), (60, 0.01));
        assert_eq!(BoostRibbons::texture(11, 0.5), (61, 0.01));
    }

    #[test]
    fn boosting_sizes_the_ribbons_and_lets_go_slowly() {
        let mut r = BoostRibbons::new(true);
        let mut input = boosting();
        r.step(&input);
        assert!((r.length - 480.0).abs() < 1e-3);
        assert_eq!((r.width, r.alpha, r.count), (15.0, 1.0, 1));
        input.boost = 0.0;
        r.step(&input);
        assert!((r.alpha - 0.95).abs() < 1e-6 && r.count == 0);
    }

    #[test]
    fn the_hands_stream_back_and_spread() {
        let mut r = BoostRibbons::new(true);
        let mut input = boosting();
        for _ in 0..30 {
            input.pos += input.velocity / 60.0;
            input.bones.hips += input.velocity / 60.0;
            for h in &mut input.bones.hands {
                *h += input.velocity / 60.0;
            }
            input.bones.board += input.velocity / 60.0;
            input.ground = input.pos;
            r.step(&input);
        }
        assert_eq!(r.count, 20);
        // The newest at the hands, the older behind and further apart.
        let (head, old) = (r.hands[r.head], r.hands[(r.head + HANDS - 10) % HANDS]);
        let hips = input.bones.hips * 0.7;
        assert!((head[0] + hips - input.bones.hands[0]).length() < 1e-2);
        assert!((old[1] - old[0]).length() > (head[1] - head[0]).length());
        // The board's ring keeps to the length.
        assert!(r.total <= r.length && r.sections > 3, "{} {} {}", r.total, r.length, r.sections);
        let d = r.draw(&input).expect("ribbons");
        assert_eq!(d.strips.len(), 3);
        assert_eq!(d.strips[0].len(), 20);
        assert_eq!(d.strips[0][0][0].rgba, [255, 255, 255, 128]);
        assert_eq!(d.strips[0][19][0].rgba[3], 0);
        // The board's points 10 cm over the ground, across the travel.
        let s = &r.board[r.newest];
        assert!((s.a.z - 10.0).abs() < 1e-3 && (s.a.y - s.b.y).abs() > 30.0);
    }

    #[test]
    fn landing_empties_the_rings() {
        let mut r = BoostRibbons::new(false);
        let mut input = boosting();
        for _ in 0..5 {
            input.pos += input.velocity / 60.0;
            r.step(&input);
        }
        input.air = true;
        r.step(&input);
        assert!(r.count > 0);
        input.air = false;
        input.boost = 0.0;
        r.step(&input);
        assert_eq!((r.count, r.total), (0, 0.0));
        assert!(r.draw(&input).is_none());
    }
}
