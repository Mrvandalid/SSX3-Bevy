//! A layout record's place on screen (`docs/code/ui.md`, *Layout records*).

use ssx3_formats::hud_layout::Record;

/// The view's flags for [`align_x`]: bit 0 mirrors x for the second view in
/// split screen, bit 1 keeps the alignment as it is when mirrored.
pub const MIRROR: u32 = 1;
pub const KEEP_ALIGN: u32 = 2;

/// `hud_align_x` (`0x21E798`): the left edge of a box `size × scale` wide
/// anchored at `x` by `align` (−1 left, 0 centre, 1 right).
pub fn align_x(x: f32, size: f32, scale: f32, align: i8, view: u32) -> f32 {
    let (mut x, mut align) = (x, i32::from(align));
    if view & MIRROR != 0 {
        x = 640.0 - x;
        if view & KEEP_ALIGN == 0 {
            align = -align;
        }
    }
    match align {
        0 => x - scale * size * 0.5,
        a if a < 1 => x,
        _ => x - scale * size,
    }
}

/// `hud_align_y` (`0x21E7F0`): the top edge, never mirrored.
pub fn align_y(y: f32, size: f32, scale: f32, align: i8) -> f32 {
    match align {
        0 => y - scale * size * 0.5,
        a if a < 1 => y,
        _ => y - scale * size,
    }
}

/// `hud_place` (`0x1F1140`): the top-left of a box at `pos`.
pub fn place(pos: [f32; 2], size: [f32; 2], scale: [f32; 2], align: [i8; 2], view: u32) -> [f32; 2] {
    [align_x(pos[0], size[0], scale[0], align[0], view), align_y(pos[1], size[1], scale[1], align[1])]
}

/// `hudlayout_pos` (`0x1E9240`).
pub fn pos(r: &Record) -> [f32; 2] {
    [f32::from(r.x), f32::from(r.y)]
}

/// `hudlayout_size` (`0x1E9268`): the record's box; a negative side takes
/// the drawn texture's (`own`, the texture record's `+0x04`/`+0x08`, which
/// the loader leaves at 1), or 0 with none.
pub fn size(r: &Record, own: Option<[f32; 2]>) -> [f32; 2] {
    let side = |v: i16, k: usize| if f32::from(v) < 0.0 { own.map_or(0.0, |o| o[k]) } else { f32::from(v) };
    [side(r.width, 0), side(r.height, 1)]
}

/// A record's colour as the quads take it: red, green, blue, alpha
/// (`hudlayout_colour_argb`, `0x1E9218`, turns the record's ARGB round).
pub fn rgba(argb: [f32; 4]) -> [f32; 4] {
    [argb[1], argb[2], argb[3], argb[0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_by_the_record() {
        assert_eq!(align_x(320.0, 100.0, 1.0, 0, 0), 270.0);
        assert_eq!(align_x(620.0, 100.0, 2.0, 1, 0), 420.0);
        assert_eq!(align_x(20.0, 100.0, 1.0, -1, 0), 20.0);
        // The second view: mirrored, its alignment flipped unless kept.
        assert_eq!(align_x(20.0, 100.0, 1.0, -1, MIRROR), 520.0);
        assert_eq!(align_x(20.0, 100.0, 1.0, -1, MIRROR | KEEP_ALIGN), 620.0);
        assert_eq!(align_y(392.0, 242.0, 1.0, 1), 150.0);
    }
}
