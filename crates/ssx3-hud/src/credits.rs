//! The credits (`cFEOptionsCredits`, id 36, `26credits`; vtable
//! `0x46BA38`; `docs/code/frontend.md`, *The credits*, read 2026-10-11):
//! the strings `kT_CREDITS…` in a scrolling text the state draws itself,
//! line by line, centred, scrolling at a speed the player changes.

use crate::draw::FontId;
use crate::ui::{Ctx, Data, Output, Screen};
use ssx3_formats::lui::name_hash;

/// The keys in the order `0x185C10` gives them: `kT_CREDITS000`–`006`,
/// `006a`, `006b`, `007`–`046`, `049`–`074`, `074a`, `075`–`080`, `087`,
/// `088`, `090`–`145`, `147`, `148`, `150`–`167`.
pub fn keys() -> Vec<String> {
    let n = |i: u32| format!("kT_CREDITS{i:03}");
    let mut k: Vec<String> = (0..7).map(n).collect();
    k.extend(["kT_CREDITS006a".into(), "kT_CREDITS006b".into()]);
    k.extend((7..0x2F).map(n));
    k.extend((0x31..0x4B).map(n));
    k.push("kT_CREDITS074a".into());
    k.extend((0x4B..0x51).map(n));
    k.extend(["kT_CREDITS087".into(), "kT_CREDITS088".into()]);
    k.extend((0x5A..0x92).map(n));
    k.extend(["kT_CREDITS147".into(), "kT_CREDITS148".into()]);
    k.extend((0x96..0xA8).map(n));
    k
}

/// The scale a plain line loses against a heading's (gp−0x59EC).
const PLAIN_SCALE_LESS: f32 = 0.1;

/// `cFEOptionsCredits`'s fields.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Credits {
    /// `+0x60`: the scroll, in pixels (−100 at first).
    pub pos: i32,
    /// `+0x64`: pixels a tick (1 at first, −8 to 8).
    pub speed: i32,
}

impl Default for Credits {
    /// `0x185A88`.
    fn default() -> Credits {
        Credits { pos: -100, speed: 1 }
    }
}

impl Credits {
    /// `0x185B08` (after `26credits` is loaded with its thread 0):
    /// `Menu0000`'s flag bit 3; `Bitmap0000` and `Bitmap0001` hidden, the
    /// latter kept (`+0x58`).
    pub fn setup(screen: &mut Screen) {
        if let Some(k) = screen.find_name("Menu0000")
            && let Data::Menu(m) = &mut screen.elements[k].data
        {
            m.flags |= 8;
        }
        for n in ["Bitmap0000", "Bitmap0001"] {
            if let Some(k) = screen.find_name(n) {
                screen.set_drawn(k, false);
            }
        }
    }

    /// `0x185C10` (then `fe_state_start_restore_menu`): `TextScroll` 600
    /// wide and hidden, given the credits' strings in order.
    pub fn start(ctx: &Ctx, screen: &mut Screen) {
        let Some(k) = screen.find_name("TextScroll") else { return };
        let h = screen.size_of(k, [0.0, 0.0])[1];
        screen.set_size(k, [600.0, h]);
        screen.set_drawn(k, false);
        for key in keys() {
            screen.scroll_set_key(ctx, k, name_hash(&key));
        }
    }

    /// `0x186428`: the scroll moved by the speed (then the input).
    pub fn update(&mut self) {
        self.pos += self.speed;
    }

    /// `0x186458` (`+0x44`): up (the input's `+0x8C`, `UIUp`) slower,
    /// to −8; down (`+0x94`, `UIDown`) faster, to 8. Taken: true.
    pub fn input(&mut self, up: bool, down: bool) -> bool {
        if up {
            if self.speed >= -7 {
                self.speed -= 1;
            }
            true
        } else if down {
            if self.speed <= 7 {
                self.speed += 1;
            }
            true
        } else {
            false
        }
    }

    /// `0x1864E8`: chosen, misc and back the thread; else both.
    pub fn answer(n: u32) -> u32 {
        if matches!(n, 6 | 8 | 9) { 0x100 } else { 0x101 }
    }

    /// The draw (`0x185FB0`, before `uistate_draw`): with `TextScroll`'s
    /// font, the line height its scale × the font's height, + 3 (a byte);
    /// as many lines as its box holds, from the line `pos ÷ height`, each
    /// down (or, scrolling back, up) by `pos mod height`; a line's leading
    /// spaces skipped; a line starting `~` puts `Bitmap0001` there, centred
    /// (shown only while one is); one starting `^` (dropped) in white at the
    /// scroll's scale, any other in the scroll's colour at its scale less
    /// 0.1, each centred across the 640. Then the scroll wraps: past the
    /// end going down it starts again from below the box, before the top
    /// going up from the end.
    pub fn draw(&mut self, ctx: &Ctx, screen: &mut Screen, out: &mut Output) {
        let Some(k) = screen.find_name("TextScroll") else { return };
        let e = screen.elements[k].clone();
        let Data::ScrollText(t) = &e.data else { return };
        let font = ctx.fonts[usize::from(t.font == 1)];
        let id = if t.font == 1 { FontId::Hud } else { FontId::Fe };
        let lh = (((e.scale[1] * font.line as f32) as i32 + 3) as i8) as i32;
        if lh == 0 {
            return;
        }
        let box_h = screen.size_of(k, [0.0, 0.0])[1];
        let shown = ((box_h / lh as f32) as i32) as i8 as i32;
        let rem = if self.pos % lh < 0 { -self.pos % lh } else { self.pos % lh };
        let bitmap = screen.find_name("Bitmap0001");
        let mut placed = false;
        let mut y = e.pos[1];
        for i in 0..shown.max(0) {
            let line = i + self.pos / lh;
            let text = usize::try_from(line).ok().and_then(|l| t.lines.get(l));
            if let Some(text) = text {
                let start = text.iter().position(|&c| c != 0x20).unwrap_or(text.len());
                let mut s = &text[start..];
                let ly = if self.pos < 1 { y + rem as f32 } else { y - rem as f32 };
                if s.first() == Some(&0x7E) && let Some(b) = bitmap {
                    placed = true;
                    let w = screen.size_of(b, [0.0, 0.0])[0];
                    screen.elements[b].pos[0] = (640.0 - w) * 0.5;
                    screen.elements[b].pos[1] = ly;
                    screen.set_drawn(b, true);
                } else {
                    let (scale, argb) = if s.first() == Some(&0x5E) {
                        s = &s[1..];
                        ([e.scale[0], e.scale[1]], [1.0; 4])
                    } else {
                        ([e.scale[0] - PLAIN_SCALE_LESS, e.scale[1] - PLAIN_SCALE_LESS], e.argb)
                    };
                    let w = font.measure_codes(s.iter().copied(), scale, [0.0, 0.0], false)[2];
                    let x = (640.0 - w) * 0.5;
                    let at = [x + f32::from(font.origin[0]) * scale[0], ly + f32::from(font.origin[1]) * scale[1]];
                    crate::ui::glyphs(font, id, s, at, scale, argb, e.layer(), out);
                }
            }
            y += lh as f32;
        }
        if !placed && let Some(b) = bitmap {
            screen.set_drawn(b, false);
        }
        let shown_h = shown * lh;
        let end = t.lines.len() as i32 * lh + shown_h;
        if self.pos < -shown_h && self.speed < 0 {
            self.pos = end;
        }
        if end < self.pos && self.speed > 0 {
            self.pos = -shown_h;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_credits_keys_and_speed() {
        let k = keys();
        assert_eq!((k[0].as_str(), k[7].as_str(), k[9].as_str()), ("kT_CREDITS000", "kT_CREDITS006a", "kT_CREDITS007"));
        assert_eq!(k.last().map(String::as_str), Some("kT_CREDITS167"));
        assert!(!k.contains(&"kT_CREDITS047".to_string()) && !k.contains(&"kT_CREDITS081".to_string()));
        let mut c = Credits::default();
        for _ in 0..20 {
            c.input(false, true);
        }
        assert_eq!(c.speed, 8);
        for _ in 0..20 {
            c.input(true, false);
        }
        assert_eq!(c.speed, -8);
    }
}
