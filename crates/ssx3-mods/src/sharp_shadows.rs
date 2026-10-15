//! The `sharp-shadows` mod (`docs/mods.md`): the riders' projected shadows
//! filled into a texture `scale` times the game's 128 texels a side, then
//! softened back to the game's softness.
//!
//! The game fills each shadow mesh flat into 128 × 128 texels, one sample a
//! texel (`ssx3_fx::shadow`, `Frame::fill`), and the terrain's shadow pass
//! samples it bilinearly: an edge ramps over one texel and steps along the
//! texels' rows and columns. With the mod the meshes are filled at `scale` ×
//! the texels, each sample where the game's grid would put it
//! (`Frame::fill_scaled`), and the texels averaged over one game texel's
//! width ([`soften`]): the same shape and the same one-texel ramp, without
//! the stairs.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the texture's scale.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "scale",
    label: "Shadow detail",
    about: "The shadows' textures this many times the game's 128 texels a side; their shape and softness stay the game's.",
    unit: "x",
    kind: OptionKind::Choice(&[2.0, 4.0]),
    default: 4.0,
}];

/// The texture's scale (1 without the mod).
pub fn scale(on: bool, options: &Options) -> usize {
    if on { options.get(Mod::SharpShadows, "scale") as usize } else { 1 }
}

/// A square of `side` texels averaged over a window `k` texels wide (one of
/// the game's texels at `k` ×), centred on each: for an even `k`, `k` + 1
/// taps a way with the end ones at half weight; for an odd one `k` taps.
/// Texels past the edge are 0 (the cleared texture). `k` 1 leaves the
/// square as it is.
pub fn soften(square: &mut [u8], side: usize, k: usize) {
    if k <= 1 {
        return;
    }
    // Only the texels a lit one reaches: the shadow fills part of its square.
    let lit = |t: &u8| *t != 0;
    let Some(first) = square.iter().position(lit) else { return };
    let last = square.iter().rposition(lit).unwrap_or(first);
    let (y0, y1) = (first / side, last / side);
    let (mut x0, mut x1) = (side, 0);
    for y in y0..=y1 {
        let row = &square[y * side..(y + 1) * side];
        if let (Some(a), Some(b)) = (row.iter().position(lit), row.iter().rposition(lit)) {
            (x0, x1) = (x0.min(a), x1.max(b));
        }
    }
    let half = k / 2;
    let (xa, xb) = (x0.saturating_sub(half), (x1 + half).min(side - 1));
    let (ya, yb) = (y0.saturating_sub(half), (y1 + half).min(side - 1));
    let (w, h) = (xb - xa + 1, yb - ya + 1);
    let even = k.is_multiple_of(2);
    // Along x, the lit rows over the reached columns, in halves of a weight:
    // a running sum over the row padded with zeros.
    let mut rows = vec![0u32; w * h];
    let mut padded = vec![0u32; w + 2 * half + 1];
    for y in y0..=y1 {
        for (p, &t) in padded[half + 1..].iter_mut().zip(&square[y * side + xa..y * side + xb + 1]) {
            *p = u32::from(t);
        }
        // padded[i + half + 1] is the row's texel i; the window of output i
        // is padded[i + 1 ..= i + 2·half + 1].
        let mut sum: u32 = padded[1..=2 * half + 1].iter().sum();
        let out = &mut rows[(y - ya) * w..(y - ya + 1) * w];
        for i in 0..w {
            if i > 0 {
                sum = sum + padded[i + 2 * half + 1] - padded[i];
            }
            out[i] = 2 * sum - if even { padded[i + 1] + padded[i + 2 * half + 1] } else { 0 };
        }
    }
    // Along y, the rows' running sum, then rounded back to the bytes.
    let total = 2 * k as u32;
    let row = |j: isize| (j >= 0 && (j as usize) < h).then(|| &rows[j as usize * w..(j as usize + 1) * w]);
    let mut acc = vec![0u32; w];
    for j in 0..=half as isize {
        if let Some(r) = row(j) {
            acc.iter_mut().zip(r).for_each(|(a, &v)| *a += v);
        }
    }
    for j in 0..h as isize {
        if j > 0 {
            if let Some(r) = row(j + half as isize) {
                acc.iter_mut().zip(r).for_each(|(a, &v)| *a += v);
            }
            if let Some(r) = row(j - half as isize - 1) {
                acc.iter_mut().zip(r).for_each(|(a, &v)| *a -= v);
            }
        }
        let out = &mut square[(ya + j as usize) * side + xa..(ya + j as usize) * side + xb + 1];
        let (lo, hi) = (row(j - half as isize), row(j + half as isize));
        for (i, o) in out.iter_mut().enumerate() {
            let ends = if even { lo.map_or(0, |r| r[i]) + hi.map_or(0, |r| r[i]) } else { 0 };
            let s = 2 * acc[i] - ends;
            *o = ((s + total * total / 2) / (total * total)).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_one_without_the_mod() {
        assert_eq!(scale(false, &Options::default()), 1);
        assert_eq!(scale(true, &Options::default()), 4);
    }

    #[test]
    fn soften_keeps_flat_areas_and_ramps_an_edge_over_one_game_texel() {
        let side = 16;
        let mut sq = vec![0u8; side * side];
        for y in 0..side {
            for x in 8..side {
                sq[y * side + x] = 40;
            }
        }
        soften(&mut sq, side, 4);
        let r: Vec<u8> = (4..12).map(|x| sq[8 * side + x]).collect();
        assert_eq!(r, [0, 0, 5, 15, 25, 35, 40, 40]);
        // Odd: a plain box of k.
        let mut sq = vec![0u8; side * side];
        sq[8 * side + 8] = 90;
        soften(&mut sq, side, 3);
        assert_eq!(sq[8 * side + 8], 10);
        assert_eq!(sq[7 * side + 9], 10);
        assert_eq!(sq[6 * side + 8], 0);
    }

    #[test]
    fn soften_is_the_weighted_window() {
        let side = 24;
        let mut seed = 7u32;
        for k in 2..=5 {
            let mut sq = vec![0u8; side * side];
            for t in sq[5 * side..19 * side].iter_mut() {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                *t = if seed >> 28 > 9 { (seed >> 20) as u8 & 0x3F } else { 0 };
            }
            let before = sq.clone();
            soften(&mut sq, side, k);
            let half = k as isize / 2;
            let weight = |d: isize| if k % 2 == 0 && d.abs() == half { 1 } else { 2 };
            let total = 2 * k as u32;
            for y in 0..side as isize {
                for x in 0..side as isize {
                    let mut s = 0u32;
                    for dy in -half..=half {
                        for dx in -half..=half {
                            let (xi, yi) = (x + dx, y + dy);
                            if (0..side as isize).contains(&xi) && (0..side as isize).contains(&yi) {
                                s += weight(dx) * weight(dy) * u32::from(before[yi as usize * side + xi as usize]);
                            }
                        }
                    }
                    let want = ((s + total * total / 2) / (total * total)) as u8;
                    assert_eq!(sq[y as usize * side + x as usize], want, "k {k} at {x}, {y}");
                }
            }
        }
    }
}
