//! What the riders' ribbon effects share (`docs/code/effects.md`, *Shared
//! pieces*): the posed bones they read, the strips they hand the renderer
//! (the board's wake [`crate::wake`], the boost ribbons [`crate::boost`],
//! the air ribbon [`crate::air_ribbon`]) and the effects' table noise.

use glam::Vec3;

/// The rider's posed bones as the effects read them, in game space (cm, Z
/// up): the model's bone matrices (`C+0x780` → `+0x30`, whose rows are the
/// bone's axes and place; `+0x34`, the same scaled by the model's scale
/// `+0x140`, `model_update`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bones {
    /// The hips (`C+0x89C`).
    pub hips: Vec3,
    /// The two hands (`C+0x8B0`, `+0x8B8`).
    pub hands: [Vec3; 2],
    /// The two feet, left and right (`C+0x918`, `+0x8E8`).
    pub feet: [Vec3; 2],
    /// The board bone (`C+0x8A4`, `board_childg`): its place and its X
    /// (along the board) and Z (across it) axes, unit length.
    pub board: Vec3,
    pub board_x: Vec3,
    pub board_z: Vec3,
    /// The model's scale, which the second table's axes carry.
    pub scale: f32,
}

/// A vertex as the renderer's strip routines take it: the place (game cm),
/// the texture's (S, T) with Q 1, and the colour (R, G, B, A, the GS's
/// 0–255 with 128 as 1.0).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vertex {
    pub pos: Vec3,
    pub st: [f32; 2],
    pub rgba: [u8; 4],
}

/// A strip as the GS draws it (PRIM 0x5C, a Gouraud textured triangle
/// strip): the pairs in order, a₀ b₀ a₁ b₁ …, so its triangles are
/// a₀ b₀ a₁, b₀ a₁ b₁, and so on.
pub type Strip = Vec<[Vertex; 2]>;

/// The render state's ALPHA_1 mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Blend {
    /// Mode 5: (Cs − Cd) × As + Cd.
    Alpha,
    /// Mode 7: Cs × As + Cd.
    Add,
}

/// One effect's draw: the renderer's texture (`gfx+0xF50` + 4 × the
/// index), whether it is clamped both ways (CLAMP_1 3; else repeated), the
/// blend, the depth test, the layer, and the strips. Every strip here is
/// drawn without writing Z.
#[derive(Debug, Clone, PartialEq)]
pub struct Draw {
    pub texture: u8,
    pub clamp: bool,
    pub blend: Blend,
    /// The renderer's default state (`0x500E20`: ZTST GEQUAL, ATST GREATER
    /// with AREF 0), as the anger mark draws; else the effects' own, ZTST
    /// GREATER with no alpha test.
    pub gequal: bool,
    pub layer: u8,
    pub strips: Vec<Strip>,
}

/// The renderer's effect textures these draw with (`data/textures/effects.ssh`;
/// the names at `0x488B20`, 12 bytes each, in the table's order).
pub const TEXTURES: [(u8, &str); 8] = [(56, "wake"), (57, "yrbn"), (58, "orbn"), (59, "rrbn"), (60, "brbn"), (61, "prbn"), (62, "psmr"), (63, "strm")];

/// The name of renderer texture `index`, if it is one of [`TEXTURES`].
pub fn texture_name(index: u8) -> Option<&'static str> {
    TEXTURES.iter().find(|t| t.0 == index).map(|t| t.1)
}

/// A GS colour channel from a float: × the scale, truncated as `cvt.w.s`
/// does, kept to a byte.
pub(crate) fn channel(v: f32, scale: f32) -> u8 {
    ((v * scale) as i32).clamp(0, 255) as u8
}

/// The noise table (`0x4456B0`): 161 floats, a smooth curve within ±0.5, 0
/// at every tenth entry.
const NOISE: [u32; 161] = [
    0x00000000, 0x3DD68BE3, 0x3E6DEE35, 0x3EB2CF31, 0x3EDD7B20, 0x3EEEEEFA, 0x3EE40A8D, 0x3EBE492C,
    0x3E8412CF, 0x3DFDE508, 0x00000000, 0xBDCE02A7, 0xBE6A66DC, 0xBEB2F640, 0xBEE0476F, 0xBEF45D20,
    0xBEEB75A7, 0xBEC68598, 0xBE8B8B69, 0xBE0889C2, 0x00000000, 0x3DFFBF83, 0x3E2A682B, 0x3E152EF9,
    0x3DAA8C15, 0x00000000, 0xBD68900C, 0xBDCB6E93, 0xBDE85F4A, 0xBDAE5F74, 0x00000000, 0x3E2CAEEA,
    0x3E9F27FE, 0x3ED0A97A, 0x3EE60653, 0x3EDDDDD3, 0x3EBB636F, 0x3E8611BA, 0x3E13E74B, 0x3D333A8A,
    0x00000000, 0x3BDCA07F, 0x3CB608D1, 0x3D2502EF, 0x3D66A22B, 0x3D8888B5, 0x3D8D8DBD, 0x3D806855,
    0x3D43E20D, 0x3CD4866A, 0x00000000, 0x3C91EC92, 0x3DC5DD90, 0x3E4BEF4A, 0x3E980000, 0x3EBBBBC7,
    0x3EC93251, 0x3EBC093E, 0x3E93C72E, 0x3E25C9E6, 0x00000000, 0xBDC5DFA8, 0xBE1AF923, 0xBE2C0874,
    0xBE1C6BCF, 0xBDE8B9FE, 0xBD7A01EF, 0xBBF7121B, 0x3D3FE9FB, 0x3D75D463, 0x00000000, 0xBD90E886,
    0xBE058EEB, 0xBE2F1993, 0xBE4106EE, 0xBE3A2E7F, 0xBE1D3FE2, 0xBDE10300, 0xBD783BE6, 0xBC96659D,
    0x00000000, 0xBC619B91, 0xBD3A2CED, 0xBDA8C1DB, 0xBDEBDF4C, 0xBE0BA301, 0xBE10C522, 0xBE03532E,
    0xBDC85660, 0xBD595DD5, 0x00000000, 0x3DDD712A, 0x3E794F6A, 0x3EBD1F60, 0x3EEBE554, 0x3F000000,
    0x3EF5BC23, 0x3ECE5647, 0x3E905122, 0x3E0C3AC9, 0x00000000, 0xBD39096C, 0xBD0793DE, 0x3CA3CEA7,
    0x3DE3E07A, 0x3E4CCCCD, 0x3E87AEFF, 0x3E93F24E, 0x3E847193, 0x3E283A97, 0x00000000, 0xBE139A39,
    0xBE909A67, 0xBEC750A0, 0xBEE61AC5, 0xBEE8BA1F, 0xBECFBE12, 0xBEA0316A, 0xBE47D524, 0xBDA111AE,
    0x00000000, 0x3D52849D, 0x3D99D6F1, 0x3D9C02B0, 0x3D76805A, 0x3D08882F, 0x3B25CE5B, 0xBC89E12A,
    0xBCDFF1D8, 0xBCC3D039, 0x00000000, 0x3DB61805, 0x3E5F1801, 0x3EB1A5A9, 0x3EE5562A, 0x3F000000,
    0x3EFC4B90, 0x3ED9CFDD, 0x3E9D6CD7, 0x3E1FE75C, 0x00000000, 0xBDFAF31B, 0xBE867C6C, 0xBEC5BAD4,
    0xBEF0D0CC, 0xBF000000, 0xBEF0D0CC, 0xBEC5BAD4, 0xBE867C6C, 0xBDFAF31B, 0x00000000, 0x3DFADF2F,
    0x3E4913E8, 0x3E655CD9, 0x3E584CAD, 0x3E2AAAC1, 0x3DD19371, 0x3D0919F0, 0xBC6D6777, 0xBCE3ED0F,
    0x00000000,
];

/// `fx_noise1d` (`0x2D15D8`): the table read at x × 160, its entry
/// wrapped to 160, interpolated linearly to the next.
pub fn noise(x: f32) -> f32 {
    let at = x * 160.0;
    let i = at as i32;
    let k = i.rem_euclid(160) as usize;
    let f = at - i as f32;
    f32::from_bits(NOISE[k]) * (1.0 - f) + f32::from_bits(NOISE[k + 1]) * f
}

/// `fx_noise_fractal` (`0x2D1650`): `octaves` of [`noise`], each at twice
/// the frequency and half the amplitude of the last, with the last added
/// once more.
pub fn noise_fractal(x: f32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut last) = (0.0, 1.0, 1.0, 0.0);
    for _ in 0..octaves {
        last = noise(x * freq) * amp;
        amp *= 0.5;
        sum += last;
        freq += freq;
    }
    sum + last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_is_zero_at_every_tenth_entry_and_within_a_half() {
        for k in 0..16 {
            assert_eq!(noise(k as f32 / 16.0), 0.0);
        }
        let most = (0..4000).map(|i| noise(i as f32 / 1000.0).abs()).fold(0.0, f32::max);
        assert!(most <= 0.5 && most > 0.45, "{most}");
    }

    #[test]
    fn the_fractal_adds_its_last_octave_twice() {
        let x = 0.3;
        let expect = noise(x) + noise(2.0 * x) * 0.5 + noise(4.0 * x) * 0.25 * 2.0;
        assert!((noise_fractal(x, 3) - expect).abs() < 1e-6);
        assert_eq!(noise_fractal(x, 0), 0.0);
    }

    #[test]
    fn the_textures_are_named() {
        assert_eq!(texture_name(56), Some("wake"));
        assert_eq!(texture_name(63), Some("strm"));
        assert_eq!(texture_name(62), Some("psmr"));
        assert_eq!(texture_name(64), None);
    }
}
