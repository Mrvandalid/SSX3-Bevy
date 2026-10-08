//! The depth fog (`docs/code/render.md`, *Full-screen passes*): its setting
//! from the WorldPainter, the CLUT it is drawn through, and which depths it
//! touches.
//!
//! Each tick the camera's effects record (view 6) asks the WorldPainter's
//! fog layer at the eye's (x, y) ([`FogQuery::at`]); `vfx_view_settings_apply`
//! (`0x2EFDC8`) hands the six values to the renderer: value 0 the density,
//! 1 the near distance, 2 the far distance, 3–5 the colour, and the mode
//! always 1. After layers 0–5, `fog_draw_view` (`0x36A6C8`) builds a CLUT
//! over the Z buffer's steps ([`Clut::build`]), copies bits 8–15 of the Z
//! buffer into the frame's alpha and draws the frame over itself through
//! the CLUT, at Z 0xFFFF with ZTST GREATER, blending (Cd − Cs) × As + Cs:
//! **pixel = fog + (pixel − fog) × visibility** wherever the depth stored
//! is less than 0xFFFF ([`Projection::fog_index`]).

use ssx3_formats::world::painter::{self, Painter};

/// `wp_query_at`'s marker for a query never made (−99999).
pub(crate) const FIRST: f32 = -99999.0;

/// The fog setting a query keeps (type 5, `wp_fog_new` `0x2BC4F0`): the
/// density, the near and far distances (cm) and the colour (0–1), current
/// values (the targets aren't read).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogQuery {
    pub values: [f32; 6],
    /// The distance moved since the values last matched a record's
    /// (−99999 before the first query).
    moved: f32,
    last: (f32, f32),
}

impl Default for FogQuery {
    /// `wp_fog_new`: density 0 (no fog drawn), near 3000, far 30,000, the
    /// colour (0.43, 0.55, 0.71) (`0x49E784`–`0x49E798`).
    fn default() -> Self {
        FogQuery { values: [0.0, 3000.0, 30000.0, 0.43, 0.55, 0.71], moved: FIRST, last: (0.0, 0.0) }
    }
}

impl FogQuery {
    /// The next query snaps (`wp_queries_restart`, `0x2C0110`).
    pub fn restart(&mut self) {
        self.moved = FIRST;
    }

    /// `wp_query_at` (`0x2C04A0`) with the record's own rate (f −99999),
    /// on the location's WorldPainter ([`query_values`], `wp_fog_blend`
    /// `0x2BCC60`). No block, layer or record resets it (`0x2BDE30`): near,
    /// far and the colour to their defaults, the distance to 0, the density
    /// kept.
    pub fn at(&mut self, painter: Option<&Painter>, x: f32, y: f32) -> [f32; 6] {
        if !query_values(&mut self.values, &mut self.moved, &mut self.last, painter, painter::setting::FOG, x, y) {
            let density = self.values[0];
            self.values = FogQuery::default().values;
            self.values[0] = density;
            self.moved = 0.0;
        }
        self.values
    }
}

/// `wp_query_at` (`0x2C04A0`) with the record's own rate (f −99999) for a
/// setting of floats (the fog's six, the light glow's seven and the screen
/// tint's six, whose blends are the same: `0x2BCC60`, `0x2BCD90`,
/// `0x2BCEE0`): the distance moved is added to
/// `moved` (not on the first query, `moved` −99999); with a record of the
/// setting under (x, y), values equal to it zero the distance, the first
/// query snaps, a rate r ≥ 0 snaps once the query has moved r, else it
/// blends by r² (each value = r² × the record's + (1 − r²) × its own); a
/// record of another type leaves them. False when there is no block,
/// layer or record there, for the caller's reset.
pub(crate) fn query_values(values: &mut [f32], moved: &mut f32, last: &mut (f32, f32), painter: Option<&Painter>, setting: usize, x: f32, y: f32) -> bool {
    let first = *moved == FIRST;
    if !first {
        *moved += ((last.0 - x) * (last.0 - x) + (last.1 - y) * (last.1 - y)).sqrt();
    }
    *last = (x, y);
    let record = painter.and_then(|p| p.layer(setting)).and_then(|l| l.record(x, y));
    let Some(record) = record else { return false };
    if record.kind != setting as u32 {
        return true;
    }
    let (Some(rate), Some(v)) = (record.rate(), (1..=values.len()).map(|i| record.value(i)).collect::<Option<Vec<f32>>>()) else {
        return true;
    };
    if values[..] == v[..] {
        *moved = 0.0;
    }
    let f = if first {
        *moved = 0.0;
        -1.0
    } else if rate >= 0.0 && rate <= *moved {
        *moved = 0.0;
        1.0
    } else {
        -rate
    };
    let f2 = f * f;
    for (value, target) in values.iter_mut().zip(v) {
        *value = f2 * target + (1.0 - f2) * *value;
    }
    true
}

/// The view's projection as the fog reads it (`render_set_projection`
/// `0x376798`, copied per view by `gfx_add_view` `0x3861D8`): a point at
/// view depth d (cm) has Z/W = m22 + m32 / d, with m22 = −16,777,215 n /
/// (f − n) and m32 = −f × m22 (the view's Z offset, 0 here): 16,777,215 at
/// the near plane n, 0 at the far plane f. (16,777,215 for the 24-bit Z
/// buffer, `gfx+0x5A40` = 0x31.)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    pub m22: f32,
    pub m32: f32,
}

impl Projection {
    pub fn new(near: f32, far: f32) -> Self {
        let m22 = (-16_777_215.0 * near) / (far - near);
        Projection { m22, m32: -far * m22 }
    }

    /// The Z stored for view depth `d` (cm), as an integer.
    pub fn z(&self, d: f32) -> i64 {
        (self.m22 + self.m32 / d).floor() as i64
    }

    /// The fog's index for a stored Z: the fog quad lies at Z 0xFFFF with
    /// ZTST GREATER, so only Z below 0xFFFF is fogged, through CLUT entry
    /// Z >> 8 (`fog_copy_depth_to_alpha` `0x36A960` copies bits 8–15).
    pub fn fog_index(z: i64) -> Option<u8> {
        (z < 0xFFFF).then(|| (z.max(0) >> 8) as u8)
    }

    /// `fog_build_clut`'s index of a distance: Z/W as an integer, >> 8,
    /// held to 0–255.
    fn clut_index(&self, d: f32) -> i32 {
        ((self.m22 + self.m32 / d) as i32 >> 8).clamp(0, 255)
    }
}

/// The 256-entry CLUT (`fog_build_clut`, `0x369EF0`; in index order here,
/// the GS's CSM1 swizzle of bits 3 and 4 aside): the fog colour × 255 with
/// alpha = the visibility × 128 at each Z step.
#[derive(Debug, Clone, PartialEq)]
pub struct Clut {
    pub colour: [u8; 3],
    pub alpha: [u8; 256],
}

/// The exponential `fog_build_clut` evaluates (the series to the seventh
/// power, `0x4A01D0`–`0x4A01E0`, in its order).
fn exp_series(x: f32) -> f32 {
    ((((((x * 0.000_198_412_73 + 0.001_388_889) * x + 0.008_333_334) * x + 0.041_666_668) * x + 0.166_666_67) * x + 0.5) * x + 1.0) * x + 1.0
}

impl Clut {
    /// The CLUT for the fog `values` (density, near, far, colour) through
    /// `projection`, in the game's mode 1 (exponential; `vfx_view_settings_apply`
    /// always sets it): n and f the near and far distances' indices; entry
    /// i < n has visibility exp(−0.1 × density × t), t = (n − max(i, f) + 1)
    /// / max(n − f + 1, 1), held to 0–1, the rest 1. `None` when the density
    /// is 0 (`fog_draw_view` draws nothing).
    pub fn build(values: &[f32; 6], projection: &Projection) -> Option<Clut> {
        let density = values[0];
        if density == 0.0 {
            return None;
        }
        let n = projection.clut_index(values[1]);
        let f = projection.clut_index(values[2]);
        let span = (n - f + 1).max(1);
        let colour = [values[3], values[4], values[5]].map(|c| (c * 255.0) as i32 as u8);
        let mut alpha = [0x80u8; 256];
        for (i, a) in alpha.iter_mut().enumerate().take(n as usize) {
            let steps = (n - (i as i32).max(f) + 1) as f32;
            let x = -(density * 0.1 * steps * (1.0 / span as f32));
            let v = exp_series(x).clamp(0.0, 1.0);
            *a = (v * 128.0) as u8;
        }
        Some(Clut { colour, alpha })
    }
}

/// `fog_apply`'s blend of one channel: ((Cd − Cs) × As >> 7) + Cs, held to
/// 0–255 (COLCLAMP).
pub fn blend(pixel: u8, fog: u8, alpha: u8) -> u8 {
    ((((i32::from(pixel) - i32::from(fog)) * i32::from(alpha)) >> 7) + i32::from(fog)).clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_projection_spans_the_z_buffer() {
        let p = Projection::new(30.0, 30000.0);
        assert!((p.z(30.0) - 16_777_215).abs() <= 2);
        assert_eq!(p.z(30000.0), 0);
        // Only what lies past about 61 m is fogged on a 300 m far plane.
        assert_eq!(Projection::fog_index(p.z(6000.0)), None);
        assert_eq!(Projection::fog_index(p.z(6200.0)), Some(251));
        assert_eq!(Projection::fog_index(p.z(30000.0)), Some(0));
        assert_eq!(Projection::fog_index(-5), Some(0));
    }

    #[test]
    fn the_clut_ramps_from_the_far_index() {
        let p = Projection::new(30.0, 30000.0);
        let clut = Clut::build(&[5.0, 3000.0, 20000.0, 0.43, 0.55, 0.71], &p).unwrap();
        assert_eq!(clut.colour, [109, 140, 181]);
        // Near 30 m clamps to 255; the far distance's index is Z(200 m) >> 8 = 32.
        assert_eq!(p.clut_index(3000.0), 255);
        assert_eq!(p.clut_index(20000.0), 32);
        // Beyond the far index the full fog: exp(−0.5) × 128.
        assert_eq!(clut.alpha[0], 77);
        assert_eq!(clut.alpha[32], 77);
        assert_eq!(clut.alpha[255], 0x80);
        assert!(clut.alpha[100] > clut.alpha[33] && clut.alpha[254] > clut.alpha[100]);
        assert!(Clut::build(&[0.0, 3000.0, 20000.0, 0.4, 0.5, 0.7], &p).is_none());
    }

    #[test]
    fn the_blend_pulls_toward_the_fog() {
        assert_eq!(blend(200, 100, 128), 200);
        assert_eq!(blend(200, 100, 0), 100);
        assert_eq!(blend(200, 100, 64), 150);
        assert_eq!(blend(0, 100, 64), 50);
    }

    #[test]
    fn a_query_snaps_first_then_blends_by_the_rate() {
        let tree = painter::QuadTree { scale: 1.0, origin: [0.0, 0.0], root: 0, outside: -1, nodes: vec![[0, 0, 0, 0]] };
        let mut data = Vec::new();
        for v in [-0.1f32, 5.0, 3000.0, 20000.0, 1.0, 1.0, 1.0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let layer = painter::Layer { tree, records: vec![painter::Record { kind: 5, data: Some(data) }] };
        let mut layers = vec![None; 14];
        layers[painter::setting::FOG] = Some(layer);
        let p = Painter { version: 0x10, layers };
        let mut q = FogQuery::default();
        assert_eq!(q.at(Some(&p), 0.0, 0.0), [5.0, 3000.0, 20000.0, 1.0, 1.0, 1.0]);
        // Off the map: reset, the density kept.
        assert_eq!(q.at(None, 0.0, 0.0), [5.0, 3000.0, 30000.0, 0.43, 0.55, 0.71]);
        // Then a blend by 0.1² = 0.01.
        let v = q.at(Some(&p), 0.0, 0.0);
        assert!((v[2] - (30000.0 - 100.0)).abs() < 0.01);
    }
}
