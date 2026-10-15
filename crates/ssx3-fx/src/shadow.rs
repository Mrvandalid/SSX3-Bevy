//! The riders' shadows (`docs/code/render.md`, *Terrain: the extra passes*;
//! `docs/code/rider.md`, `rider_shadow`): each frame a visible rider's
//! shadow meshes are drawn flat into a 128 × 128 texture seen from straight
//! above, and the near terrain patches the shadow's box reaches are drawn
//! again with that texture projected on them, taken off the frame.
//!
//! `rider_shadow` (`0x122898`) frames the light (`shadow_frame` `0x374840`):
//! the feet's midpoint, the board's up as a hint, the light from (0, 0, −1),
//! an orthographic box around six bones widened by 70 cm a side
//! ([`Frame::new`]); clears the texture (PSMCT16, `shadow_alloc_texture`
//! `0x3754D0`) to black and draws the shadow meshes into it in a flat grey
//! (`model_draw_flat` `0x310670`: 0.3 × 128 for the body, and for the board
//! and bindings (part ids 1, 2) none on the ground; [`grey`]). `shadow_submit`
//! (`0x3753D0`) hands the renderer its clip box and texture matrix; the
//! Bézier manager draws each 8 × 8 or mixed patch whose box the clip box
//! doesn't wholly exclude ([`Frame::touches`]) once more per shadow, with the
//! texture as its second texture (clamped) at the texture matrix's
//! coordinates (the kind-1 program's routine 364), under the lightmap pass's
//! ALPHA_2 mode 8: (Cd − Cs) × As, As = 0x80 for a 16-bit texture under the
//! frame's TEXA (0x80, 0x80): **the pixel less the texel**, held to 0
//! ([`darken`]).

use glam::{Mat4, Vec3, Vec4};

/// The shadow texture's side (`+0x174`, `+0x178`).
pub const SIZE: usize = 128;

/// The light's direction (`0x4A5840`, set once by `rider_shadow`).
pub const LIGHT: Vec3 = Vec3::new(0.0, 0.0, -1.0);

/// How far the box reaches past the bones on each side (cm).
const MARGIN: f32 = 70.0;

/// The up hint's nudge when it lies along the light ([gp−0x2800]).
const NUDGE: f32 = 0.01;

/// The clip box's depth row ([gp−0x27FC], [gp−0x27F8]): depth 0 to 3000 cm
/// along the light from the centre maps to −1 to 1.
const DEPTH_SCALE: f32 = 0.00066688895;
const DEPTH_OFFSET: f32 = -1.0006669;

/// A rider's shadow frame (`shadow_frame`): the light's view and the three
/// projections it builds, as matrices on column vectors (game axes, cm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The world to the light's frame: x along the side, y along the hint's
    /// rest, z along the light, the centre at the origin.
    pub view: Mat4,
    /// The box in the light's frame: x and y from and to, each widened.
    pub bounds: [f32; 4],
    /// The clip box the patches are tested against (`+0x90`).
    pub clip: Mat4,
    /// The texture's coordinates, 0–1 across the box, v downward (`+0xD0`).
    pub texture: Mat4,
    /// Where the shadow meshes are drawn into the texture: clip space with
    /// y downward (`+0x110`), to pixels as x × 64 + 64.
    pub raster: Mat4,
}

fn unit(v: Vec3) -> Vec3 {
    let l = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if l != 0.0 { v * (1.0 / l) } else { v }
}

impl Frame {
    /// `shadow_frame` from the centre, the up hint, the light's direction
    /// and the bones that bound the shadow (head, hands, feet, hips): the
    /// side is the hint across the light, the second axis the light across
    /// the side; the bones' extents along the two widened by 70 cm.
    pub fn new(centre: Vec3, up: Vec3, light: Vec3, bones: &[Vec3]) -> Frame {
        let mut u = unit(up);
        let l = unit(light);
        if u == l || u == -l {
            u.x += NUDGE;
        }
        let s = unit(Vec3::new(u.y * l.z - u.z * l.y, u.z * l.x - u.x * l.z, u.x * l.y - u.y * l.x));
        let t = unit(Vec3::new(l.y * s.z - l.z * s.y, l.z * s.x - l.x * s.z, l.x * s.y - l.y * s.x));
        let off = |a: Vec3| -(centre.x * a.x + centre.y * a.y + centre.z * a.z);
        let row = |a: Vec3| Vec4::new(a.x, a.y, a.z, off(a));
        let view = Mat4::from_cols_array_2d(&[row(s).into(), row(t).into(), row(l).into(), [0.0, 0.0, 0.0, 1.0]]).transpose();
        let (mut a0, mut a1, mut b0, mut b1) = (f32::MAX, -f32::MAX, f32::MAX, -f32::MAX);
        for &p in bones {
            let a = p.x * s.x + p.y * s.y + p.z * s.z + off(s);
            let b = p.x * t.x + p.y * t.y + p.z * t.z + off(t);
            (a0, a1, b0, b1) = (a0.min(a), a1.max(a), b0.min(b), b1.max(b));
        }
        let (a0, a1, b0, b1) = (a0 - MARGIN, a1 + MARGIN, b0 - MARGIN, b1 + MARGIN);
        let (ra, rb) = (a1 - a0, b1 - b0);
        let rows = |r: [[f32; 4]; 4]| Mat4::from_cols_array_2d(&r).transpose();
        let clip = rows([[2.0 / ra, 0.0, 0.0, -(a1 + a0) / ra], [0.0, 2.0 / rb, 0.0, -(b1 + b0) / rb], [0.0, 0.0, DEPTH_SCALE, DEPTH_OFFSET], [0.0, 0.0, 0.0, 1.0]]) * view;
        let texture = rows([[1.0 / ra, 0.0, 0.0, -a0 / ra], [0.0, -1.0 / rb, 0.0, b0 / rb + 1.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]]) * view;
        let raster = rows([[2.0 / ra, 0.0, 0.0, -(a1 + a0) / ra], [0.0, -2.0 / rb, 0.0, (b1 + b0) / rb], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]]) * view;
        Frame { view, bounds: [a0, a1, b0, b1], clip, texture, raster }
    }

    /// The renderer's box test (`gfx_shadows_touching_box` `0x37DAC8`, the
    /// VU0 routine at pair 174): the box's eight corners through the clip
    /// box; false only when every corner lies beyond the same face (x, y or
    /// z past ±w).
    pub fn touches(&self, min: Vec3, max: Vec3) -> bool {
        let mut all = 0x3Fu32;
        for k in 0..8 {
            let p = Vec3::new(if k & 1 == 0 { min.x } else { max.x }, if k & 2 == 0 { min.y } else { max.y }, if k & 4 == 0 { min.z } else { max.z });
            let c = self.clip * p.extend(1.0);
            let w = c.w.abs();
            let flags = u32::from(c.x > w) | u32::from(c.x < -w) << 1 | u32::from(c.y > w) << 2 | u32::from(c.y < -w) << 3 | u32::from(c.z > w) << 4 | u32::from(c.z < -w) << 5;
            all &= flags;
        }
        all == 0
    }

    /// A point's pixel in the texture (GS coordinates: pixel (i, j) samples
    /// at (i, j)).
    fn pixel(&self, p: Vec3) -> (f32, f32) {
        let c = self.raster * p.extend(1.0);
        (c.x * (SIZE / 2) as f32 + (SIZE / 2) as f32, c.y * (SIZE / 2) as f32 + (SIZE / 2) as f32)
    }

    /// Draws a triangle (game axes) into `texture` (one byte a texel, the
    /// grey every channel holds) in `value`: every pixel whose sample point
    /// lies inside it, edges on the top and left.
    pub fn fill(&self, texture: &mut [u8], tri: [Vec3; 3], value: u8) {
        self.fill_scaled(texture, 1, tri, value);
    }

    /// [`Frame::fill`] into a texture `scale` times as fine (`scale` × 128
    /// texels a side; the `sharp-shadows` mod, `ssx3_mods::sharp_shadows`):
    /// fine texel j samples the game's texture coordinates at
    /// (j + ½) / `scale` − ½ (in game texels), so that the fine texels'
    /// centres lie where the game's samples, shifted by the half texel the
    /// game's texel centres add, fall between them. `scale` 1 is `fill`.
    pub fn fill_scaled(&self, texture: &mut [u8], scale: usize, tri: [Vec3; 3], value: u8) {
        let size = SIZE * scale;
        let fine = |(x, y): (f32, f32)| {
            if scale == 1 {
                (x, y)
            } else {
                let k = scale as f32;
                ((x + 0.5) * k - 0.5, (y + 0.5) * k - 0.5)
            }
        };
        let [a, b, c] = tri.map(|p| fine(self.pixel(p)));
        let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        let (a, b, c) = if area < 0.0 { (a, c, b) } else { (a, b, c) };
        let x0 = a.0.min(b.0).min(c.0).ceil().max(0.0) as usize;
        let x1 = a.0.max(b.0).max(c.0).floor().min((size - 1) as f32);
        let y0 = a.1.min(b.1).min(c.1).ceil().max(0.0) as usize;
        let y1 = a.1.max(b.1).max(c.1).floor().min((size - 1) as f32);
        if x1 < 0.0 || y1 < 0.0 {
            return;
        }
        let edge = |p: (f32, f32), q: (f32, f32), x: f32, y: f32| (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0);
        // Top-left: an edge going up or left on the screen keeps its pixels.
        let owns = |p: (f32, f32), q: (f32, f32)| q.1 < p.1 || (q.1 == p.1 && q.0 < p.0);
        for y in y0..=y1 as usize {
            let mut was_inside = false;
            for x in x0..=x1 as usize {
                let (fx, fy) = (x as f32, y as f32);
                let inside = [(a, b), (b, c), (c, a)].iter().all(|&(p, q)| {
                    let e = edge(p, q, fx, fy);
                    e > 0.0 || (e == 0.0 && owns(p, q))
                });
                if inside {
                    texture[y * size + x] = value;
                } else if was_inside {
                    // A triangle's pixels in a row are one run.
                    break;
                }
                was_inside = inside;
            }
        }
    }
}

/// A shadow mesh's grey in the texture (`model_draw_flat`'s colours, × 128
/// truncated into RGBAQ by `gfx_draw_character_flat` `0x37B088`, kept to
/// five bits a channel by the PSMCT16 target and read back × 8): the board
/// and bindings (part ids 1 and 2) none on the ground (physics mode 0) and
/// 0.3 ([gp−0x78C0]) otherwise, every other part 0.3 ([gp−0x78BC]).
pub fn grey(part_id: i16, on_ground: bool) -> u8 {
    const BOARD: f32 = 0.3;
    const BODY: f32 = 0.3;
    let v = if (part_id - 1) as u16 <= 1 {
        if on_ground { 0.0 } else { BOARD }
    } else {
        BODY
    };
    ((v * 128.0) as i32 as u8) & 0xF8
}

/// The shadow pass's blend on one channel (ALPHA_2 mode 8 with As = 0x80,
/// COLCLAMP): the pixel less the texel, held to 0.
pub fn darken(pixel: u8, texel: u8) -> u8 {
    pixel.saturating_sub(texel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing() -> Frame {
        // A rider 180 cm tall standing at the origin, feet together.
        let bones = [Vec3::new(0.0, 0.0, 170.0), Vec3::new(-30.0, 10.0, 100.0), Vec3::new(30.0, -10.0, 100.0), Vec3::new(-10.0, 0.0, 5.0), Vec3::new(10.0, 0.0, 5.0), Vec3::new(0.0, 0.0, 95.0)];
        Frame::new(Vec3::new(0.0, 0.0, 5.0), Vec3::Z, LIGHT, &bones)
    }

    #[test]
    fn the_frame_looks_down_with_the_hint_nudged() {
        let f = standing();
        // Straight down: the hint (up) lay along the light, so it was nudged
        // along x, and the side came out as y; the box reaches the hands'
        // 10 and 30 cm and 70 more.
        assert!((f.view.row(2).truncate() - LIGHT).length() < 1e-6);
        assert!((f.view.row(0).truncate() - Vec3::Y).length() < 1e-6);
        let [a0, a1, b0, b1] = f.bounds;
        assert!((a1 - a0 - 160.0).abs() < 1e-2 && (b1 - b0 - 200.0).abs() < 1e-2, "{:?}", f.bounds);
        // The texture's middle lies under the box's middle.
        let mid = f.texture * Vec4::new(0.0, 0.0, -100.0, 1.0);
        assert!((mid.x - 0.5).abs() < 1e-3 && (mid.y - 0.5).abs() < 1e-3, "{mid}");
    }

    #[test]
    fn the_box_test_takes_the_ground_below_and_not_above() {
        let f = standing();
        assert!(f.touches(Vec3::new(-500.0, -500.0, -20.0), Vec3::new(500.0, 500.0, 0.0)));
        // Wholly above the feet, or 40 m below, or off to the side.
        assert!(!f.touches(Vec3::new(-500.0, -500.0, 50.0), Vec3::new(500.0, 500.0, 60.0)));
        assert!(!f.touches(Vec3::new(-500.0, -500.0, -4100.0), Vec3::new(500.0, 500.0, -4000.0)));
        assert!(!f.touches(Vec3::new(300.0, -500.0, -20.0), Vec3::new(500.0, 500.0, 0.0)));
    }

    #[test]
    fn a_triangle_fills_its_pixels() {
        let f = standing();
        let mut t = vec![0u8; SIZE * SIZE];
        f.fill(&mut t, [Vec3::new(-20.0, -20.0, 0.0), Vec3::new(20.0, -20.0, 0.0), Vec3::new(0.0, 20.0, 0.0)], grey(0, true));
        let filled = t.iter().filter(|&&v| v != 0).count();
        // 800 cm² at 0.8 by 0.64 pixels a centimetre: about 410 pixels.
        assert!((380..440).contains(&filled), "{filled}");
        assert_eq!(t[64 * SIZE + 64], 32);
        assert_eq!((grey(1, true), grey(2, false), grey(5, true)), (0, 32, 32));
        assert_eq!(darken(200, 32), 168);
        assert_eq!(darken(20, 32), 0);
    }
}
