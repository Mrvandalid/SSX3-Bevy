//! The UI fonts as the game looks glyphs up, measures, wraps and lays out
//! strings (`docs/code/ui.md`, *Fonts*; `docs/formats/sfn.md`).
//!
//! Strings are bytes (Latin-1); the HUD's are ASCII.

use ssx3_formats::sfn;

/// A glyph as the loader keeps it (12 bytes; the advance read signed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Glyph {
    pub code: u16,
    pub width: u8,
    pub height: u8,
    /// Its rectangle's top-left in the atlas, in pixels.
    pub x: u16,
    pub y: u16,
    pub advance: i8,
    pub left: i8,
    pub top: i8,
}

/// A font's metrics (`UI Font`, built by `0x3912D8`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Metrics {
    glyphs: Vec<Glyph>,
    /// The run of consecutive codes from the first glyph's, found by index.
    first: u16,
    last: u16,
    /// The glyph of code 0xAC, which a code missing above the run takes.
    default: Option<usize>,
    /// The lowest glyph bottom (height + top), the font's `+0x14`: the line
    /// height the HUD stacks lines by.
    pub line: i32,
    /// The file's offset at 0x10/0x11, added to where a string is drawn.
    pub origin: [i8; 2],
    /// The atlas's size in pixels.
    pub atlas: [u32; 2],
}

impl Metrics {
    /// `0x3912D8`: the glyphs copied, the direct run found, code 0xAC kept as
    /// the default and code 0xA0 given the space's metrics.
    pub fn new(font: &sfn::Font) -> Metrics {
        let file: Vec<Glyph> = font
            .glyphs
            .iter()
            .map(|g| Glyph { code: g.code, width: g.width, height: g.height, x: g.x, y: g.y, advance: g.advance as i8, left: g.left, top: g.top })
            .collect();
        let mut glyphs = file.clone();
        let first = glyphs.first().map_or(0, |g| g.code);
        let (mut last, mut space, mut default, mut line) = (first, 0, None, 0);
        for (i, g) in glyphs.iter_mut().enumerate() {
            if i != 0 && u32::from(g.code) == u32::from(last) + 1 {
                last = g.code;
            }
            match g.code {
                0x20 => space = i,
                0xAC => default = Some(i),
                0xA0 => *g = Glyph { code: 0xA0, ..file[space] },
                _ => {}
            }
            line = line.max(i32::from(g.height) + i32::from(g.top));
        }
        Metrics { glyphs, first, last, default, line, origin: font.origin, atlas: [font.atlas_width, font.atlas_height] }
    }

    /// The glyph for a byte (`0x391B00`, `0x378348`): by index within the
    /// run, by a binary search above it (the default when not there), none
    /// below it.
    pub fn lookup(&self, code: u8) -> Option<&Glyph> {
        self.lookup_code(u16::from(code))
    }

    /// The same for a 16-bit character (the UI's texts, `0x391D40`,
    /// `0x391980`).
    pub fn lookup_code(&self, c: u16) -> Option<&Glyph> {
        if c < self.first {
            None
        } else if c > self.last {
            let from = usize::from(self.last - self.first);
            match self.glyphs.get(from..).map(|g| g.binary_search_by_key(&c, |g| g.code)) {
                Some(Ok(i)) => self.glyphs.get(from + i),
                _ => self.default.map(|i| &self.glyphs[i]),
            }
        } else {
            self.glyphs.get(usize::from(c - self.first))
        }
    }

    /// `0x391B00`: a string's box at a scale, `[left, top, width, height]`
    /// as the game returns it: the glyphs' extents from the pen's start
    /// (the right and bottom edges plus the left and top ones), then the
    /// drop shadow's offset added on its side. `to_advance` measures each
    /// glyph's right edge at its advance instead of its ink.
    pub fn measure(&self, text: &[u8], scale: [f32; 2], shadow: [f32; 2], to_advance: bool) -> [f32; 4] {
        self.measure_codes(text.iter().map(|&c| u16::from(c)), scale, shadow, to_advance)
    }

    /// [`Metrics::measure`] over 16-bit characters (`0x391D40`).
    pub fn measure_codes(&self, text: impl IntoIterator<Item = u16>, scale: [f32; 2], shadow: [f32; 2], to_advance: bool) -> [f32; 4] {
        let [sx, sy] = scale;
        let mut r = [0.0f32; 4];
        let mut pen = 0.0f32;
        for c in text.into_iter().take_while(|&c| c != 0) {
            let Some(g) = self.lookup_code(c) else { continue };
            let advance = f32::from(g.advance) * sx;
            r[0] = (pen + f32::from(g.left) * sx).min(r[0]);
            r[1] = (f32::from(g.top) * sy).min(r[1]);
            r[3] = ((i32::from(g.top) + i32::from(g.height)) as f32 * sy).max(r[3]);
            let right = if to_advance { pen + advance } else { pen + (i32::from(g.left) + i32::from(g.width)) as f32 * sx };
            r[2] = right.max(r[2]);
            pen += advance;
        }
        r[2] += r[0];
        r[3] += r[1];
        if shadow[0] < 0.0 {
            r[0] -= shadow[0];
            r[2] -= shadow[0];
        } else {
            r[2] += shadow[0];
        }
        if shadow[1] < 0.0 {
            r[1] -= shadow[1];
            r[3] -= shadow[1];
        } else {
            r[3] += shadow[1];
        }
        r
    }

    /// `0x391F80`: the first line of `text` that fits `width` at the scale
    /// (less the shadow's reach), broken after the last word that fits, or
    /// mid-word when the first word doesn't; at most `max − 1` bytes. The
    /// line and where the rest starts (its leading spaces skipped), or
    /// `None` when the text is done.
    pub fn wrap<'t>(&self, text: &'t [u8], scale_x: f32, width: f32, shadow_x: f32, max: usize) -> (Vec<u8>, Option<&'t [u8]>) {
        let width = (width - shadow_x.abs()).max(0.0);
        let text = &text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())];
        let (mut extent, mut carry, mut last) = (0.0f32, 0.0f32, None::<usize>);
        let rest_after = |last: Option<usize>| {
            let mut k = last.map_or(0, |l| l + 1);
            while text.get(k) == Some(&b' ') {
                k += 1;
            }
            &text[k..]
        };
        let mut i = 0;
        while i < text.len() {
            let c = text[i];
            if c == b' ' {
                if width <= extent {
                    return (text[..last.map_or(0, |l| l + 1)].to_vec(), Some(rest_after(last)));
                }
                if i > 0 && text[i - 1] != b' ' {
                    last = Some(i - 1);
                }
            }
            if let Some(g) = self.lookup(c) {
                let right = (i32::from(g.left) + i32::from(g.width)) as f32 * scale_x;
                extent += carry + right;
                carry = f32::from(g.advance) * scale_x - right;
            }
            if width <= extent && last.is_none() {
                return (text[..i].to_vec(), Some(&text[i..]));
            }
            i += 1;
            if i == max.saturating_sub(1) {
                break;
            }
        }
        if width <= extent { (text[..last.map_or(0, |l| l + 1)].to_vec(), Some(rest_after(last))) } else { (text[..i].to_vec(), None) }
    }

    /// `0x378348` (the 2D path): each glyph's rectangle on screen for a
    /// string drawn with its pen at (x, y): the pen plus (left, top) × the
    /// scale, the glyph's size × the scale; the pen moves by the advance.
    pub fn layout(&self, text: &[u8], x: f32, y: f32, scale: [f32; 2]) -> Vec<([f32; 2], [f32; 2], Glyph)> {
        self.layout_codes(text.iter().map(|&c| u16::from(c)), x, y, scale)
    }

    /// [`Metrics::layout`] over 16-bit characters (`0x391980`).
    pub fn layout_codes(&self, text: impl IntoIterator<Item = u16>, x: f32, y: f32, scale: [f32; 2]) -> Vec<([f32; 2], [f32; 2], Glyph)> {
        let mut pen = x;
        let mut out = Vec::new();
        for c in text.into_iter().take_while(|&c| c != 0) {
            let Some(g) = self.lookup_code(c) else { continue };
            out.push(([pen + f32::from(g.left) * scale[0], y + f32::from(g.top) * scale[1]], [f32::from(g.width) * scale[0], f32::from(g.height) * scale[1]], *g));
            pen += f32::from(g.advance) * scale[0];
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A font of the space (advance 4), 'A' (6 wide, advance 7), 'B' (5
    /// wide, left 1, advance 6), 0xA0 and 0xAC: the direct run is the space
    /// alone, the rest found by search.
    pub fn font() -> Metrics {
        let g = |code: u16, width: u8, advance: u8, left: i8, top: i8| sfn::Glyph { code, x: code, y: 0, width, height: 10, advance, left, top };
        let f = sfn::Font {
            line_height: 12,
            origin: [0, 0],
            glyphs: vec![g(0x20, 1, 4, 0, 2), g(0x41, 6, 7, 0, 2), g(0x42, 5, 6, 1, 1), g(0xA0, 9, 9, 0, 0), g(0xAC, 3, 3, 0, 0)],
            kerning: vec![(0x41, 0x42, -2)],
            atlas_width: 256,
            atlas_height: 16,
            coverage: vec![],
        };
        Metrics::new(&f)
    }

    #[test]
    fn looks_up_as_the_loader() {
        let m = font();
        assert_eq!(m.lookup(b' ').map(|g| g.code), Some(0x20));
        assert_eq!(m.lookup(b'A').map(|g| g.code), Some(0x41));
        assert_eq!(m.lookup(b'B').map(|g| g.code), Some(0x42));
        // Missing above the run: the default (0xAC); below the first: none.
        assert_eq!(m.lookup(b'Z').map(|g| g.code), Some(0xAC));
        assert_eq!(m.lookup(0x10), None);
        // The no-break space takes the space's metrics.
        assert_eq!(m.lookup(0xA0).map(|g| (g.code, g.width, g.advance)), Some((0xA0, 1, 4)));
        assert_eq!(m.line, 12);
    }

    #[test]
    fn measures_ink_and_shadow() {
        let m = font();
        // "AB": A from 0 to 6, B's ink from 7+1 to 7+6 = 13; tops 1, bottoms 12.
        let r = m.measure(b"AB", [1.0, 1.0], [0.0, 0.0], false);
        assert_eq!(r, [0.0, 0.0, 13.0, 12.0]);
        let r = m.measure(b"AB", [2.0, 1.0], [2.0, 2.0], false);
        assert_eq!(r, [0.0, 0.0, 28.0, 14.0]);
        // Kerning is never applied.
        assert_eq!(m.measure(b"AB", [1.0, 1.0], [0.0, 0.0], true)[2], 13.0);
    }

    #[test]
    fn wraps_after_the_last_word_that_fits() {
        let m = font();
        // "AA AA" reaches 31 by ink, so 32 holds it and not the next word.
        let (line, rest) = m.wrap(b"AA AA AA", 1.0, 32.0, 0.0, 50);
        assert_eq!(line, b"AA AA");
        assert_eq!(rest, Some(&b"AA"[..]));
        let (line, rest) = m.wrap(b"AA", 1.0, 26.0, 0.0, 50);
        assert_eq!((line.as_slice(), rest), (&b"AA"[..], None));
        // A first word too long breaks where it overflows.
        let (line, rest) = m.wrap(b"AAAAA", 1.0, 20.0, 0.0, 50);
        assert_eq!((line.as_slice(), rest), (&b"AA"[..], Some(&b"AAA"[..])));
    }

    #[test]
    fn lays_out_glyphs_by_advance() {
        let m = font();
        let q = m.layout(b"AB", 10.0, 20.0, [2.0, 1.0]);
        assert_eq!(q.iter().map(|(p, s, _)| (*p, *s)).collect::<Vec<_>>(), [([10.0, 22.0], [12.0, 10.0]), ([26.0, 21.0], [10.0, 10.0])]);
    }
}
