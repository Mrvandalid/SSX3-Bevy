//! The light glow (`docs/code/render.md`, *Full-screen passes*): its
//! setting from the WorldPainter and the GS bytes each of its draws takes.
//!
//! Each tick the camera's effects record (view 6, `+0x08`) asks the
//! WorldPainter's light-glow layer at the eye's (x, y) ([`GlowQuery::at`]);
//! `vfx_view_settings_apply` (`0x2EFDC8`) copies the seven values to the
//! globals `[gp+0x12FC]`–`[gp+0x130C]`, `[gp+0x1318]`, `[gp+0x131C]`, and
//! `gfx_apply_view_settings` (`0x386190`) to the view (`gfx+0x6CD4`). After
//! layers 6–8, `glow_draw_view` (`0x36C2D0`) draws, with s the seven
//! values, nothing when its four strengths are 0, else:
//!
//! 1. the frame shrunk into a 256 × 256 buffer (`0x36B518`, bilinear, the
//!    texels × s3 × 127.5 >> 7);
//! 2. the threshold (`glow_threshold` `0x36BCC8`): (buffer − s0 × 127.5) ×
//!    (s1 × 127.5) >> 7, held at 0;
//! 3. three rounds, each adding the buffer back over the frame when its
//!    strength is set (`0x36BED8`: frame × (s4 × 127.5) >> 7 + texel ×
//!    strength >> 7, bilinear) and then halving it (`0x36B518`: four
//!    bilinear taps four texels apart, each × (s2 × 127.5 / 4) >> 7,
//!    added);
//! 4. with the fourth strength set, the last buffer added back.
//!
//! The four strengths are `[gp+0x1310]`, `[gp+0x1314]` (0: written by
//! nothing but the debug menu) and s5, s6, each × 127.5. Every byte is the
//! value × 127.5 truncated (`cvt.w.s`), each step held to 0–255 ([`Glow`]).

use ssx3_formats::world::painter::{self, Painter};

use crate::fog::{FIRST, query_values};

/// The light-glow setting a query keeps (type 6, `wp_lightglow_new`
/// `0x2BC558`, vtable `0x484718`): seven values, the current ones (the
/// getters `0x2C1218`–`0x2C1248`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowQuery {
    pub values: [f32; 7],
    moved: f32,
    last: (f32, f32),
}

/// `wp_lightglow_new`'s values and its reset's (`0x2BDE68`).
const DEFAULT: [f32; 7] = [1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0];

impl Default for GlowQuery {
    fn default() -> Self {
        GlowQuery { values: DEFAULT, moved: FIRST, last: (0.0, 0.0) }
    }
}

impl GlowQuery {
    /// The next query snaps (`wp_queries_restart`, `0x2C0110`).
    pub fn restart(&mut self) {
        self.moved = FIRST;
    }

    /// `wp_query_at` (`0x2C04A0`) with the record's own rate, on the
    /// location's WorldPainter (`wp_lightglow_blend` `0x2BCD90`, equality
    /// `0x2BD8F8`: the seven values). No block, layer or record resets it
    /// (`0x2BDE68`): the values to (1, 1, 1, 1, 1, 0, 0), the distance 0.
    pub fn at(&mut self, painter: Option<&Painter>, x: f32, y: f32) -> [f32; 7] {
        if !query_values(&mut self.values, &mut self.moved, &mut self.last, painter, painter::setting::LIGHT_GLOW, x, y) {
            self.values = DEFAULT;
            self.moved = 0.0;
        }
        self.values
    }
}

/// The halvings' tap offset (`[gp+0x1320]` = 2.0, × 16: 32 sixteenths of
/// a texel), which puts the second tap 2 × 32 / 16 = 4 texels from the
/// first.
pub const TAP_SPREAD: f32 = 4.0;

/// The shrink buffer's side (2^`[gp+0x12F8]`, 8).
pub const BUFFER: u32 = 256;

/// What `glow_draw_view` draws with, as GS bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glow {
    /// The shrink's vertex colour (s3).
    pub shrink: u32,
    /// The threshold's colour (s0) and its FIX (s1).
    pub threshold: u32,
    pub threshold_fix: u32,
    /// Each halving tap's vertex colour (s2 × 127.5 / 4).
    pub tap: u32,
    /// The add-backs' FIX on the frame (s4).
    pub frame_fix: u32,
    /// The rounds' strengths: buffer k (256 >> k on a side) added back when
    /// non-zero.
    pub strengths: [u32; 4],
}

impl Glow {
    /// None where `glow_draw_view` draws nothing: the four strengths 0
    /// (`[gp+0x1310]`, `[gp+0x1314]` being 0, s5 and s6 × 127.5 under 1).
    pub fn new(s: [f32; 7]) -> Option<Self> {
        let byte = |v: f32| ((v * 127.5) as i32).clamp(0, 255) as u32;
        let strengths = [0, 0, byte(s[5]), byte(s[6])];
        if strengths == [0; 4] {
            return None;
        }
        Some(Glow { shrink: byte(s[3]), threshold: byte(s[0]), threshold_fix: byte(s[1]), tap: ((s[2] * 127.5) / 4.0) as i32 as u32 & 0xFF, frame_fix: byte(s[4]), strengths })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glow_takes_its_bytes_and_skips_without_strength() {
        assert_eq!(Glow::new(DEFAULT), None);
        // Location 16's: a threshold of 1.6, the shrink × 1.5, the frame ×
        // 0.9 and the last buffer added at 1.
        let g = Glow::new([1.6, 1.0, 1.0, 1.5, 0.9, 0.0, 1.0]).unwrap();
        assert_eq!((g.shrink, g.threshold, g.threshold_fix, g.tap, g.frame_fix, g.strengths), (191, 204, 127, 31, 114, [0, 0, 0, 127]));
    }

    #[test]
    fn no_record_resets_the_glow() {
        let mut q = GlowQuery { values: [0.5; 7], ..GlowQuery::default() };
        assert_eq!(q.at(None, 0.0, 0.0), DEFAULT);
    }
}
