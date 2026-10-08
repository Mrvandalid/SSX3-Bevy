//! The screen tint (`docs/code/render.md`, *Full-screen passes*): its
//! setting from the WorldPainter and the GS colours it is drawn with.
//!
//! Each tick the camera's effects record (view 6, `+0x0C`) asks the
//! WorldPainter's screen-tint layer at the eye's (x, y) ([`TintQuery::at`]);
//! `vfx_view_settings_apply` (`0x2EFDC8`) hands its six values to the
//! renderer (`gfx+0x6CA4` + 0x18·view). After the light glow,
//! `tint_draw_view` (`0x38FFF0`) skips values (1, 1, 1, 0, 0, 0); else
//! `tint_apply` (`0x390138`) draws the frame over itself (nearest texels,
//! no blending, Z ALWAYS without writes) with the vertex colour of values
//! 0–2 × 127.5 under MODULATE, **pixel × colour >> 7**, then, when values
//! 3–5 × 127.5 has a part above 0, flat sprites of that colour with
//! alpha 0x80 blended Cs × As >> 7 + Cd: **+ colour**, each held to 255
//! ([`Tint`]).

use ssx3_formats::world::painter::{self, Painter};

use crate::fog::{FIRST, query_values};

/// The screen-tint setting a query keeps (type 7, `wp_screentint_new`
/// `0x2BC5B8`, vtable `0x4844E0`): a colour to multiply and one to add, the
/// current values (the targets aren't read; the getters `0x2C1250`–
/// `0x2C1278` give the current ones).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TintQuery {
    pub values: [f32; 6],
    moved: f32,
    last: (f32, f32),
}

/// `wp_screentint_new`'s values and its reset's (`0x2BDE98`).
const DEFAULT: [f32; 6] = [1.0, 1.0, 1.0, 0.0, 0.0, 0.0];

impl Default for TintQuery {
    fn default() -> Self {
        TintQuery { values: DEFAULT, moved: FIRST, last: (0.0, 0.0) }
    }
}

impl TintQuery {
    /// The next query snaps (`wp_queries_restart`, `0x2C0110`).
    pub fn restart(&mut self) {
        self.moved = FIRST;
    }

    /// `wp_query_at` (`0x2C04A0`) with the record's own rate, on the
    /// location's WorldPainter (`wp_screentint_blend` `0x2BCEE0`, equality
    /// `0x2BD9A0`: the six values). No block, layer or record resets it
    /// (`0x2BDE98`): the values to (1, 1, 1, 0, 0, 0), the distance 0.
    pub fn at(&mut self, painter: Option<&Painter>, x: f32, y: f32) -> [f32; 6] {
        if !query_values(&mut self.values, &mut self.moved, &mut self.last, painter, painter::setting::SCREEN_TINT, x, y) {
            self.values = DEFAULT;
            self.moved = 0.0;
        }
        self.values
    }
}

/// What `tint_apply` draws: the colours' GS bytes, each value × 127.5
/// truncated (`cvt.w.s`; the disc's values lie in 0–1.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tint {
    /// MODULATE's vertex colour: 128 would keep a pixel, so values of 1
    /// (127) darken it by a step.
    pub multiply: [u32; 3],
    /// The added colour (all 0: no sprites).
    pub add: [u32; 3],
}

impl Tint {
    /// None where `tint_draw_view` draws nothing: values exactly
    /// (1, 1, 1, 0, 0, 0).
    pub fn new(values: [f32; 6]) -> Option<Self> {
        if values == DEFAULT {
            return None;
        }
        let byte = |v: f32| (v * 127.5) as i32 as u32 & 0xFF;
        Some(Tint { multiply: [0, 1, 2].map(|i| byte(values[i])), add: [3, 4, 5].map(|i| byte(values[i])) })
    }

    /// One channel's 8-bit value after the tint.
    pub fn apply(&self, channel: usize, pixel: u32) -> u32 {
        let modulated = ((pixel * self.multiply[channel]) >> 7).min(255);
        (modulated + self.add[channel]).min(255)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tint_multiplies_then_adds_in_gs_steps() {
        assert_eq!(Tint::new(DEFAULT), None);
        // Location 8's blue shade, and a lift with its multiply at 1.
        let shade = Tint::new([0.7, 0.7, 1.1, 0.0, 0.0, 0.0]).unwrap();
        assert_eq!((shade.multiply, shade.add), ([89, 89, 140], [0; 3]));
        assert_eq!([0, 1, 2].map(|c| shade.apply(c, 200)), [139, 139, 218]);
        assert_eq!(shade.apply(2, 255), 255);
        let lift = Tint::new([1.0, 1.0, 1.0, 0.12, 0.12, 0.18]).unwrap();
        assert_eq!((lift.multiply, lift.add), ([127; 3], [15, 15, 22]));
        assert_eq!(lift.apply(0, 255), 255);
        assert_eq!(lift.apply(0, 100), 114);
    }

    #[test]
    fn no_record_resets_the_tint() {
        let mut q = TintQuery { values: [0.5; 6], ..TintQuery::default() };
        assert_eq!(q.at(None, 0.0, 0.0), DEFAULT);
    }
}
