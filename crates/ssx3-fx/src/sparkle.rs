//! The snow's sparkles (`docs/code/render.md`, *Sparkles*): points scattered
//! over the near terrain patches the Detail System marks, each lit as the
//! camera moves (`bezier_draw_sparkles` `0x38D1E0`, the kind-4 VU1 program's
//! routine at pair 652).
//!
//! Each frame every flagged patch (header word 3 bit 23, material flag 0x80)
//! drawn at the finest level on some edge gets a number of sparkles by its
//! size; the VU routine seeds its random generator from the patch's
//! coefficients, so each patch's sparkles lie in the same places frame after
//! frame, 12 cm over the surface; a sparkle shows where a random direction
//! meets the camera's up axis turned by the sparkle matrix (which spins with
//! the camera's position), as bright as that dot.

use glam::Vec3;
use ssx3_formats::world::painter::{self, Painter};
use ssx3_formats::world::mesh::Lod;
use ssx3_formats::world::patch::Patch;

/// The Detail System's "PS2 Sparkle Count" (gp+0x1270, 8) and the scale
/// with it (gp−0x26BC, 1/3,000,000).
const COUNT: f32 = 8.0;
const PER_AREA: f32 = 3.333_333_3e-7;
/// "Sparkle Spin Scale" (gp+0x126C): radians a centimetre of the camera's
/// travel turns the sparkle matrix.
const SPIN: f32 = -0.0045;
/// The sparkle sizes (gp+0x1274–0x127C): half a sparkle (cm), the least and
/// the most half-size on the screen (GS pixels).
pub const SIZE: f32 = 10.0;
pub const MIN_HALF: f32 = 0.0;
pub const MAX_HALF: f32 = 3.0;
/// How high over the surface a sparkle floats (the routine's I = 12).
const LIFT: f32 = 12.0;
/// The routine's seed offset (`loi`, 0x3F85A5A5) and direction offset (1.5).
const SEED: f32 = f32::from_bits(0x3F85_A5A5);

/// Whether the patch carries sparkles (header word 3's material flag 0x80).
pub fn flagged(patch: &Patch) -> bool {
    patch.header[3] & 0x80_0000 != 0
}

/// Whether the patch is drawn at the finest level on some edge (an edge of
/// 8 vertices, [`Lod::finest`]): only the lists of all-8 patches and of
/// mixed ones with an 8 get sparkles, at the full count.
pub fn finest(patch: &Patch, eye: Vec3) -> bool {
    Lod::of(patch, eye.to_array()).finest()
}

/// The sparkles on a patch: its box's diagonal squared × 8 × 1/3,000,000 ×
/// the camera's Surface setting (gfx+0xC4, view record 6's), truncated.
pub fn count(patch: &Patch, surface: f32) -> i32 {
    let d = Vec3::from(patch.bounds_max) - Vec3::from(patch.bounds_min);
    ((d.x * d.x + d.y * d.y + d.z * d.z) * COUNT * PER_AREA * surface) as i32
}

/// A sum as the VU's adder rounds it: toward zero.
pub(crate) fn vadd(a: f32, b: f32) -> f32 {
    let exact = f64::from(a) + f64::from(b);
    let near = exact as f32;
    if near != 0.0 && f64::from(near).abs() > exact.abs() { f32::from_bits(near.to_bits() - 1) } else { near }
}

/// A product as the VU's multiplier rounds it: toward zero.
pub(crate) fn vmul(a: f32, b: f32) -> f32 {
    let exact = f64::from(a) * f64::from(b);
    let near = exact as f32;
    if near != 0.0 && f64::from(near).abs() > exact.abs() { f32::from_bits(near.to_bits() - 1) } else { near }
}

/// The VU's random generator as PCSX2 models it: `RINIT` takes a value's
/// mantissa under the exponent of 1.0, `RNEXT` shifts a 23-bit register
/// left feeding back bits 4 and 22.
pub(crate) fn rinit(v: f32) -> u32 {
    0x3F80_0000 | (v.to_bits() & 0x7F_FFFF)
}

pub(crate) fn rnext(r: &mut u32) -> f32 {
    let feed = ((*r >> 4) ^ (*r >> 22)) & 1;
    *r = ((*r << 1) ^ feed) & 0x7F_FFFF | 0x3F80_0000;
    f32::from_bits(*r)
}

/// The sparkle matrix (`bezier_man_flush` `0x38AEC0`, `+0x3E0`): the
/// identity turned about X by the camera's y, then about Y by its x, then
/// about Z by its z, each × −0.0045 wrapped to a turn (× 1/2π, the fraction,
/// × 2π); its three rows.
pub fn sparkle_matrix(eye: Vec3) -> [Vec3; 3] {
    let wrap = |c: f32| {
        let t = c * SPIN * 0.159_154_94;
        (t - (t as i32) as f32) * std::f32::consts::TAU
    };
    let mut m = [Vec3::X, Vec3::Y, Vec3::Z];
    for (axis, angle) in [(Vec3::X, wrap(eye.y)), (Vec3::Y, wrap(eye.x)), (Vec3::Z, wrap(eye.z))] {
        let (s, c) = angle.sin_cos();
        let t = 1.0 - c;
        let (x, y, z) = (axis.x, axis.y, axis.z);
        let r = [
            Vec3::new(t * x * x + c, t * y * x - s * z, t * z * x + s * y),
            Vec3::new(t * x * y + s * z, t * y * y + c, t * z * y - s * x),
            Vec3::new(t * x * z - s * y, t * y * z + s * x, t * z * z + c),
        ];
        m = r.map(|row| m[0] * row.x + m[1] * row.y + m[2] * row.z);
    }
    m
}

/// The direction the sparkles are lit by (the routine's vf18): the view
/// matrix's row for the world's Z (VU 2, the guard band's world-to-clip
/// matrix, [`guard_band`]: its Z axis as the camera's right, up and forward
/// see it, through the guard band's x and y scales and the depth term) turned by the sparkle
/// matrix, its third row taken for both the depth and the w terms (the
/// routine loads row 2 twice).
pub fn light_direction(m: &[Vec3; 3], clip_z: [f32; 4]) -> Vec3 {
    m[0] * clip_z[0] + m[1] * clip_z[1] + m[2] * clip_z[2] + m[2] * clip_z[3]
}

/// The guard band's share of the view's x and y scales for one of `views`
/// views side by side on the 512 × 512 frame (`render_set_projection`
/// `0x376798`: `gfx+0x57C0` = the view's scale × its extent / (2048 − 2 |its
/// centre's offset from the frame's|)): the kind-4 program's VU 0–3 are the
/// guard band's clip matrix (`gfx+0x5800`, the view block's `+0x80`), sent
/// as the sparkles' state follows the terrain's kind (`0x364798`).
pub fn guard_band(views: usize) -> (f32, f32) {
    let width = 512.0 / views.max(1) as f32;
    // Each view's centre lies 256 − width / 2 off the frame's.
    (width / (2048.0 - (512.0 - width)), 512.0 / 2048.0)
}

/// The camera's world-to-clip row for the world's Z, from the Z components
/// of its right, up and forward axes, the projection's x and y scales and
/// its planes.
pub fn clip_z_row(right_z: f32, up_z: f32, forward_z: f32, sx: f32, sy: f32, near: f32, far: f32) -> [f32; 4] {
    [right_z * sx, up_z * sy, forward_z * (far + near) / (far - near), forward_z]
}

/// One sparkle: its place (cm) and its alpha (0–128, the vertex's: the dot
/// held to 1, × 128, truncated).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sparkle {
    pub pos: Vec3,
    pub alpha: u8,
}

/// The routine's walk over a patch: `count` candidates, each a point at
/// random (u, v) and a random direction in ±0.5; those whose direction
/// meets `light` (positive dot) show. The generator is reseeded twice a
/// candidate from sums of the patch's coefficients and the last candidate's
/// numbers, in the routine's order.
pub fn scatter(patch: &Patch, count: i32, light: Vec3) -> Vec<Sparkle> {
    // The coefficients as the block stores them, highest power first, w 1.
    let q: Vec<[f32; 4]> = (0..16).map(|k| {
        let c = patch.coeffs[15 - k];
        [c[0], c[1], c[2], 1.0]
    }).collect();
    let add3 = |a: [f32; 4], b: [f32; 4]| [vadd(a[0], b[0]), vadd(a[1], b[1]), vadd(a[2], b[2])];
    let q01 = add3(q[0], q[1]).map(|v| vadd(v, SEED));
    let mut q12 = add3(q[1], q[2]).map(|v| vadd(v, SEED));
    let mut d = [vadd(vadd(q[1][0], q[2][3]), SEED), vadd(vadd(q[2][1], q[1][1]), SEED), vadd(vadd(q[3][2], q[0][3]), SEED)];
    let s19z = vadd(q01[2], q01[1]);
    q12[2] = vadd(q12[2], q12[1]);
    let mut u_seed = vadd(s19z, q01[0]); // vf21.z
    let mut v_seed = vadd(q12[2], q12[0]); // vf22.z
    let (mut u3, mut u2, mut v3) = (0.0f32, 0.0f32, 0.0f32);
    let mut out = Vec::new();
    for _ in 0..count.max(0) {
        d[2] = vadd(d[2], u3);
        d[0] = vadd(d[0], u2);
        d[1] = vadd(d[1], v_seed);
        let mut seed = vadd(d[0], v3);
        d[0] = vadd(d[0], d[1]);
        d[1] = vadd(d[1], d[2]);
        let mut r = rinit(seed);
        d[2] = rnext(&mut r);
        r = rinit(d[0]);
        seed = vadd(u_seed, v_seed);
        d[0] = rnext(&mut r);
        r = rinit(d[1]);
        d[1] = rnext(&mut r);
        let v_next_seed = vadd(v_seed, seed);
        r = rinit(seed);
        let ru = rnext(&mut r);
        let dir = Vec3::new(d[0] - 1.5, d[1] - 1.5, d[2] - 1.5);
        d = dir.to_array();
        r = rinit(v_next_seed);
        let rv = rnext(&mut r);
        let (u, v) = (ru - 1.0, rv - 1.0);
        u_seed = u;
        v_seed = v;
        // The weights feed the next seeds: the VU's rounding.
        u2 = vmul(u, u);
        u3 = vmul(u2, u);
        let v2 = vmul(v, v);
        v3 = vmul(v2, v);
        let dot = dir.x * light.x + dir.y * light.y + dir.z * light.z;
        if dot < 0.0 {
            continue;
        }
        // The rows by u (u³, u², u, 1), then across them by v.
        let row = |k: usize| -> Vec3 {
            let p = |i: usize| Vec3::new(q[i][0], q[i][1], q[i][2]);
            p(4 * k) * u3 + p(4 * k + 1) * u2 + p(4 * k + 2) * u + p(4 * k + 3)
        };
        let pos = row(0) * v3 + row(1) * v2 + row(2) * v + row(3) + Vec3::Z * LIFT;
        out.push(Sparkle { pos, alpha: (dot.min(1.0) * 128.0) as u8 });
    }
    out
}

/// The camera's Surface setting (type 10, `0x2BC6A8`: 1.0, reset to 1.0),
/// asked as the fog is ([`crate::fog::FogQuery`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceQuery {
    pub value: f32,
    moved: f32,
    last: (f32, f32),
}

impl Default for SurfaceQuery {
    fn default() -> Self {
        SurfaceQuery { value: 1.0, moved: -99999.0, last: (0.0, 0.0) }
    }
}

impl SurfaceQuery {
    pub fn restart(&mut self) {
        self.moved = -99999.0;
    }

    /// `wp_query_at` with the record's rate; no record resets it to 1.0
    /// and the distance to 0 (`0x2BDF08`).
    pub fn at(&mut self, painter: Option<&Painter>, x: f32, y: f32) -> f32 {
        let first = self.moved == -99999.0;
        if !first {
            self.moved += ((self.last.0 - x) * (self.last.0 - x) + (self.last.1 - y) * (self.last.1 - y)).sqrt();
        }
        self.last = (x, y);
        let record = painter.and_then(|p| p.layer(painter::setting::SURFACE)).and_then(|l| l.record(x, y));
        let Some(record) = record else {
            (self.value, self.moved) = (1.0, 0.0);
            return self.value;
        };
        let (Some(rate), Some(value)) = (record.rate(), record.value(1)) else { return self.value };
        if record.kind != painter::setting::SURFACE as u32 {
            return self.value;
        }
        if self.value == value {
            self.moved = 0.0;
        }
        let f = if first {
            self.moved = 0.0;
            -1.0
        } else if rate >= 0.0 && rate <= self.moved {
            self.moved = 0.0;
            1.0
        } else {
            -rate
        };
        self.value = f * f * value + (1.0 - f * f) * self.value;
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> Patch {
        let mut coeffs = [[0.0; 3]; 16];
        coeffs[0] = [0.0, 0.0, 50.0];
        coeffs[4] = [1000.0, 0.0, 0.0];
        coeffs[1] = [0.0, 1000.0, 0.0];
        Patch {
            header: [0, 0, 0, 0x80_0029],
            lightmap_rect: [0.0, 0.0, 1.0, 1.0],
            uvs: [[0.0; 2]; 4],
            coeffs,
            sphere: [0.0; 4],
            bounds_min: [0.0, 0.0, 50.0],
            bounds_max: [1000.0, 1000.0, 50.0],
            corners: [[0.0, 0.0, 50.0], [1000.0, 0.0, 50.0], [0.0, 1000.0, 50.0], [1000.0, 1000.0, 50.0]],
            texture: 0,
            lightmap: 0,
            tail: [0; 6],
            id: 0,
            stream: (0, 0),
        }
    }

    #[test]
    fn the_vu_adder_rounds_toward_zero() {
        assert_eq!(vadd(1.0, f32::EPSILON / 4.0), 1.0);
        assert_eq!(vadd(-1.0, -f32::EPSILON / 4.0), -1.0);
        assert_eq!(vadd(1.5, 2.25), 3.75);
    }

    #[test]
    fn the_generator_stays_in_one_to_two() {
        let mut r = rinit(123.456);
        for _ in 0..1000 {
            let v = rnext(&mut r);
            assert!((1.0..2.0).contains(&v));
        }
    }

    #[test]
    fn a_patch_scatters_the_same_sparkles_over_itself() {
        let p = flat();
        assert!(flagged(&p));
        // A 10 m patch: 2 000 000 cm² × 8 / 3 000 000 = 5 sparkles.
        assert_eq!(count(&p, 1.0), 5);
        let up = Vec3::new(0.3, 0.2, 0.9);
        let a = scatter(&p, 400, up);
        assert_eq!(a, scatter(&p, 400, up));
        assert!(a.len() > 100 && a.len() < 300, "{}", a.len());
        for s in &a {
            assert!((s.pos.z - 62.0).abs() < 1e-3);
            assert!((-1.0..=1001.0).contains(&s.pos.x) && (-1.0..=1001.0).contains(&s.pos.y));
        }
        assert!(scatter(&p, 400, -up).len() < 400 - a.len() + 5);
    }

    #[test]
    fn only_the_near_patches_sparkle() {
        let p = flat();
        assert!(finest(&p, Vec3::new(500.0, 500.0, 200.0)));
        assert!(!finest(&p, Vec3::new(500.0, 9000.0, 200.0)));
    }

    #[test]
    fn the_guard_band_reaches_2048_pixels() {
        assert_eq!(guard_band(1), (0.25, 0.25));
        assert_eq!(guard_band(2), (256.0 / 1792.0, 0.25));
    }

    #[test]
    fn the_sparkle_matrix_turns_with_the_camera() {
        let m = sparkle_matrix(Vec3::ZERO);
        assert!((m[0] - Vec3::X).length() < 1e-6 && (m[2] - Vec3::Z).length() < 1e-6);
        let m = sparkle_matrix(Vec3::new(0.0, 0.0, 1000.0));
        assert!((m[2] - Vec3::Z).length() < 1e-5);
        assert!((m[0].dot(m[1])).abs() < 1e-5 && (m[0].length() - 1.0).abs() < 1e-5);
    }
}
