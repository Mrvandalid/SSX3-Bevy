//! The marker beam over a rider (`Rider+0xB00`; `docs/code/effects.md`,
//! *The marker beam*): a tall strip of texture 43 `beam` rising from the
//! head bone up the camera's up axis, its colour pulsing once a second
//! while the rider is a player's. Shown with two players over the other
//! player in each view, with one over the AI riders in the rival events.

use glam::Vec3;

use crate::ribbon::{Blend, Draw, Vertex, channel};

/// The renderer's texture the beam draws with (`gfx+0xFFC`: 43, `beam`
/// in `data/textures/effects.ssh`).
pub const TEXTURE: (u8, &str) = (43, "beam");

/// The pulse's rate (gp+0x253C, set at run time: 2π a second) and the
/// tick's step (gp−0x3A38).
pub const RATE: f32 = std::f32::consts::TAU;
const STEP: f32 = 0.016_666_668;
/// 1 / 2π and 2π (gp−0x3A34, gp−0x3A30), the phase kept within a turn.
const INV_TURN: f32 = 0.159_154_94;
const TURN: f32 = 6.283_185_5;

/// The strip's heights over the head (cm: 130, gp−0x3A28, gp−0x3A2C) and
/// its half width along the camera's side (85).
const RISE: f32 = 130.0;
const TOP: f32 = 20_130.0;
const END: f32 = 20_260.0;
const HALF_WIDTH: f32 = 85.0;

/// A rider's beam (0x38 bytes): the phase (`+0x04`), the two colours (`+0x08`
/// and `+0x18`, alpha first) and the colour now (`+0x28`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beam {
    pub phase: f32,
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub colour: [f32; 4],
}

impl Default for Beam {
    /// `fx_beam_reset` (`0x2E3658`): (alpha 0.5, red) and (0.7, 1, 0.7,
    /// 0.7) (gp−0x3A3C 0.7), the colour the first, the phase 0.
    fn default() -> Beam {
        let a = [0.5, 1.0, 0.0, 0.0];
        Beam { phase: 0.0, a, b: [0.7, 1.0, 0.7, 0.7], colour: a }
    }
}

/// Whether a rider's beam is shown in a view (`fx_beam_draw` `0x2E3820`):
/// with fewer than two players (the GameModule's `+0x84` → `+0x0C` →
/// `+0x7C`), over an AI rider while the event type (`0x535612`) is 4 or 5
/// and the event's kind (`GameModule+0x78` → `+0x1BC`) 14–16; with two or
/// more, over a player's rider while the views drawn (`+0x84` → `+0x84`,
/// `+0x10`) are more than one and the view isn't the rider's player's
/// (`+0x14` against `Rider+0x870`), and with `0x534530` set over a rider
/// without `+0x87C` instead; never over a rider an interface drives
/// (`+0xAC4`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub players: u32,
    pub event_type: u8,
    /// The event's kind (`+0x1BC`), none where the port doesn't know it.
    pub event_kind: Option<u32>,
    pub views: u32,
    /// The view's player (`+0x14`).
    pub view_player: i32,
    /// `0x534530` (never set in the port's modes).
    pub flag_534530: bool,
}

impl Shown {
    /// For a rider: whether it is a player's (the movement's `+0x44`),
    /// its player (`+0x870`), `+0x87C`, and whether an interface drives it.
    pub fn of(&self, human: bool, player: i32, c87c: bool, driven: bool) -> bool {
        let mut on = if self.players < 2 {
            !human && (4..=5).contains(&self.event_type) && self.event_kind.is_some_and(|k| (14..=16).contains(&k))
        } else {
            let mut on = human && self.views > 1 && self.view_player != player;
            if self.flag_534530 {
                on = !c87c;
            }
            on
        };
        if driven {
            on = false;
        }
        on
    }
}

impl Beam {
    /// `fx_beam_step` (`0x2E3700`, the riders' tick): for a player's rider,
    /// the phase on by the rate a tick, brought within half a turn of 0, and
    /// the colour t × the first + (1 − t) × the second, t = 0.5 + 0.5 sin.
    pub fn step(&mut self, human: bool, rate: f32) {
        if !human {
            return;
        }
        let p = self.phase + rate * STEP;
        let k = p * INV_TURN + 0.5;
        let mut whole = k as i32 as f32;
        if k < whole {
            whole -= 1.0;
        }
        self.phase = p - whole * TURN;
        let t = self.phase.sin() * 0.5 + 0.5;
        let u = 1.0 - t;
        for i in 0..4 {
            self.colour[i] = t * self.a[i] + u * self.b[i];
        }
    }

    /// `fx_beam_draw`'s strip (eight vertices, `gfx+0x10D8` `+0x23C`): at
    /// the head bone's place (the first bone table), up the camera's up
    /// axis and across its side axis, alpha 0 at the head, the colour's at
    /// 130 cm and at 201.3 m, 0 at 202.6 m; the colour × 255 and its alpha
    /// × 128, truncated. Additive (ALPHA_1 mode 7), layer 7, Z writes off.
    pub fn draw(&self, head: Vec3, side: Vec3, up: Vec3) -> Draw {
        let [a, r, g, b] = self.colour;
        let rgb = [channel(r, 255.0), channel(g, 255.0), channel(b, 255.0)];
        let lit = channel(a, 128.0);
        let side = side * HALF_WIDTH;
        let pair = |at: Vec3, t: f32, alpha: u8| {
            let rgba = [rgb[0], rgb[1], rgb[2], alpha];
            [Vertex { pos: at - side, st: [0.0, t], rgba }, Vertex { pos: at + side, st: [1.0, t], rgba }]
        };
        let strip = vec![pair(head, 1.0, 0), pair(head + up * RISE, 0.0, lit), pair(head + up * TOP, 1.0, lit), pair(head + up * END, 0.0, 0)];
        Draw { texture: TEXTURE.0, clamp: false, blend: Blend::Add, gequal: false, layer: 7, strips: vec![strip] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulses_once_a_second_for_players() {
        let mut b = Beam::default();
        b.step(false, RATE);
        assert_eq!(b, Beam::default());
        for _ in 0..15 {
            b.step(true, RATE);
        }
        // A quarter of a second: sin ≈ 1, the first colour.
        assert!((b.colour[2] - 0.0).abs() < 1e-3 && (b.colour[0] - 0.5).abs() < 1e-3);
        for _ in 0..45 {
            b.step(true, RATE);
        }
        assert!(b.phase.abs() < 1e-3);
    }

    #[test]
    fn shown_over_the_other_player() {
        let s = Shown { players: 2, event_type: 0, event_kind: None, views: 2, view_player: 0, flag_534530: false };
        assert!(s.of(true, 1, false, false));
        assert!(!s.of(true, 0, false, false));
        assert!(!s.of(false, -1, false, false));
        assert!(!s.of(true, 1, false, true));
        assert!(!Shown { views: 1, ..s }.of(true, 1, false, false));
    }

    #[test]
    fn the_strip() {
        let d = Beam::default().draw(Vec3::ZERO, Vec3::Y, Vec3::Z);
        let s = &d.strips[0];
        assert_eq!(s.len(), 4);
        assert_eq!(s[1][0].pos, Vec3::new(0.0, -85.0, 130.0));
        assert_eq!(s[1][0].rgba, [255, 0, 0, 64]);
        assert_eq!(s[3][1].rgba[3], 0);
    }
}
