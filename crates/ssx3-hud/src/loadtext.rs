//! The loading text (`LoadIndicator`, the GameModule's `+0x94`;
//! `docs/code/fe-screens-4.md`, *The loading text*): "Loading" at the
//! bottom right with a turning square to its left, drawn over everything
//! while some game state wants it (a bit each).
//!
//! Who wants it (`loadtext_show` `0x1F3708`, `loadtext_hide` `0x1F3720`):
//! - bit 0: the transport's flight being readied (state 14's phase 2 at
//!   its channel-1 situations 0xD and 0x13); taken away by the set-up's
//!   enter (state 1), the start's (state 10) and a replay's (state 16);
//! - bit 1: a cinematic holding the player frozen with the `hud` screen up
//!   (`scriptengine_tick`);
//! - bit 2: the event's set-up (state 1) before its phase 3;
//! - bit 3: World Circuit's retry (state 13) as it places the riders again,
//!   until it is left;
//! - bit 4: the finish (state 5) until its cinematic has loaded (phase 1).

use crate::draw::{FontId, Quad, Source};
use crate::font::Metrics;

/// `ov_pulse_tick`'s step a tick (gp−0x555C).
const PULSE_STEP: f32 = 0.016_666_668;
/// The text's right edge, its square's centre height (gp−0x5558), its
/// scale (gp−0x5554), and the share of a line it is raised by (gp−0x5550).
const RIGHT: f32 = 620.0;
const BASE: f32 = 445.0;
const SCALE: f32 = 0.7;
const RAISE: f32 = 0.35;
/// The font's drop shadow while it draws (gp+0x1E38, gp+0x1E3C: 3, set the
/// first time), and what it puts back after (2, 2).
const SHADOW: [f32; 2] = [3.0, 3.0];
/// The square: its centre this far left of the text, its half height, and
/// its half width at the pulse's ends.
const SQUARE_LEFT: f32 = 17.0;
const SQUARE: f32 = 18.0;
/// The text's colour (A, R, G, B: opaque yellow, `+0x40`–`+0x4C` set to
/// 1, 1, 1, 0) and its shadow's (opaque black); text reaches the GS at
/// 204/255 of its colour.
const ARGB: [f32; 4] = [1.0, 1.0, 1.0, 0.0];
const TEXT_RGB: f32 = 204.0 / 255.0;
/// The layer: the draw state's bits 5–9 all set.
const LAYER: i32 = 31;

/// The loading text's object: `+0x04` the bits of who wants it, `+0x08`
/// the pulse.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LoadText {
    pub wanted: u32,
    pub pulse: f32,
}

impl LoadText {
    /// `loadtext_show` (`0x1F3708`): `bit` wants it.
    pub fn show(&mut self, bit: u32) {
        self.wanted |= 1 << bit;
    }

    /// `loadtext_hide` (`0x1F3720`): `bit` no longer wants it; with none
    /// left the pulse goes back to 0.
    pub fn hide(&mut self, bit: u32) {
        self.wanted &= !(1 << bit);
        if self.wanted == 0 {
            self.pulse = 0.0;
        }
    }

    /// `ov_pulse_tick` (`0x1F31D0`, in the GameModule's tick): while
    /// wanted, the pulse up by 1/60, wrapped back below 2.
    pub fn tick(&mut self) {
        if self.wanted != 0 {
            self.pulse += PULSE_STEP;
            while self.pulse > 2.0 {
                self.pulse -= 2.0;
            }
        }
    }

    /// `loadtext_draw` (`0x1F3228`, from the GameModule's 2D draw after
    /// the UI stack), while wanted: over the whole 640 × 480 frame (its
    /// viewport and orthographic view, which draw nothing), `text` in
    /// `fefont` at 0.7 its base scale with a (3, 3) shadow, right-aligned
    /// at x 620, its top at 445 − its line height × 0.35; then left of it
    /// a white square (`renderer_sprite`, `0x377830`, which takes a centre
    /// and half sizes) centred at (x − 17, 445), 36 high and
    /// |pulse − 1| × 36 wide, so it seems to turn, on the text's layer,
    /// textured (UV 0–1) with the draw state's texture (`+0x10`) set to the
    /// graphics manager's `+0x1068`: the renderer's texture table's entry
    /// 70, `LOADICON` (`effects.ssh`'s `load`).
    pub fn draw(&self, font: &Metrics, text: &str) -> Vec<Quad> {
        if self.wanted == 0 {
            return Vec::new();
        }
        let scale = [SCALE, SCALE];
        let width = font.measure_codes(text.encode_utf16(), scale, SHADOW, false)[2];
        let x = RIGHT - width;
        let y = BASE - font.line as f32 * RAISE;
        let mut out = Vec::new();
        // `font_draw16`: the origin × the scale added; the shadow first, a
        // layer down, then the text.
        let pen = [x + f32::from(font.origin[0]) * scale[0], y + f32::from(font.origin[1]) * scale[1]];
        let [aw, ah] = [font.atlas[0] as f32, font.atlas[1] as f32];
        for (offset, argb, layer) in [(SHADOW, [1.0, 0.0, 0.0, 0.0], LAYER - 1), ([0.0, 0.0], ARGB, LAYER)] {
            let rgba = [argb[1] * TEXT_RGB, argb[2] * TEXT_RGB, argb[3] * TEXT_RGB, argb[0]];
            for (pos, size, g) in font.layout_codes(text.encode_utf16(), pen[0] + offset[0], pen[1] + offset[1], scale) {
                let uv = [f32::from(g.x) / aw, f32::from(g.y) / ah, (f32::from(g.x) + f32::from(g.width)) / aw, (f32::from(g.y) + f32::from(g.height)) / ah];
                out.push(Quad { source: Source::Font(FontId::Fe), uv, pos, size, rgba, layer, anchor: crate::draw::CENTRE });
            }
        }
        let half = [(self.pulse - 1.0).abs() * SQUARE, SQUARE];
        let centre = [x - SQUARE_LEFT, BASE];
        out.push(Quad { source: Source::Particle(crate::draw::LOADICON), uv: [0.0, 0.0, 1.0, 1.0], pos: [centre[0] - half[0], centre[1] - half[1]], size: [2.0 * half[0], 2.0 * half[1]], rgba: [1.0; 4], layer: LAYER, anchor: crate::draw::CENTRE });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pulse runs while wanted and wraps below 2; the last bit taken
    /// away puts it back to 0, another left keeps it.
    #[test]
    fn the_pulse_runs_while_wanted() {
        let mut t = LoadText::default();
        t.tick();
        assert_eq!(t.pulse, 0.0);
        t.show(4);
        t.show(1);
        for _ in 0..130 {
            t.tick();
        }
        assert!(t.pulse > 0.0 && t.pulse <= 2.0, "{}", t.pulse);
        t.hide(4);
        assert!(t.pulse > 0.0);
        t.hide(1);
        assert_eq!((t.wanted, t.pulse), (0, 0.0));
    }
}
