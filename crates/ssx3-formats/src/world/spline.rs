//! Splines (`.ssb` blocks of kind 8): race lines, rails and paths. Spec: `docs/formats/world.md`.
//!
//! A spline is a chain of cubic segments, each stored as polynomial
//! coefficients like the patches: `P(t) = a + b·t + c·t² + d·t³`, `t` in `[0, 1]`.

use crate::bytes::Reader;
use crate::{Result, bad};

use super::patch::Vec3;

const FORMAT: &str = "spline";
const HEADER: usize = 48;
const SEGMENT: usize = 144;

#[derive(Debug, Clone)]
pub struct Spline {
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub segments: Vec<Segment>,
    /// The header's other words: +0x00, +0x1C, +0x24, +0x28, +0x2C.
    pub words: [u32; 5],
}

#[derive(Debug, Clone)]
pub struct Segment {
    /// `[a, b, c, d]`: the coefficients of `1, t, t², t³`.
    pub coeffs: [Vec3; 4],
    /// The float at +0x0C; looks like the segment's length (cm).
    pub length: f32,
    /// A cubic from distance into the segment to its parameter (`+0x50`:
    /// t = ((a d + b) d + c) d + e for a, b, c, e), and the distance along
    /// the spline where it starts (`+0x84`): the game moves things along
    /// splines by distance (`0x344B10`, `docs/code/scripts.md`).
    pub arc: [f32; 4],
    pub start: f32,
    /// The segment's box (`+0x6C`, `+0x78`): what the loader files it in
    /// the octree by (`octree_key`) and the spline queries test
    /// (`spline_segment_nearest`, `0x334BF0`).
    pub bounds: ([f32; 3], [f32; 3]),
}

impl Segment {
    pub fn eval(&self, t: f32) -> Vec3 {
        let [a, b, c, d] = self.coeffs;
        std::array::from_fn(|k| a[k] + t * (b[k] + t * (c[k] + t * d[k])))
    }

    /// dP/dt.
    pub fn tangent(&self, t: f32) -> Vec3 {
        let [_, b, c, d] = self.coeffs;
        std::array::from_fn(|k| b[k] + t * (2.0 * c[k] + t * 3.0 * d[k]))
    }

    /// The parameter `distance` cm along the spline lies at in this segment.
    pub fn param_at(&self, distance: f32) -> f32 {
        let d = distance - self.start;
        let [a, b, c, e] = self.arc;
        ((a * d + b) * d + c) * d + e
    }
}

impl Spline {
    /// Its length: the last segment's start plus its length (`0x344FB0`).
    pub fn length(&self) -> f32 {
        self.segments.last().map_or(0.0, |s| s.start + s.length)
    }

    /// The point and the tangent (dP/dt) `distance` cm along it, wrapped to
    /// its length (`0x344D10`, `0x344B10`).
    pub fn at_distance(&self, distance: f32) -> Option<(Vec3, Vec3)> {
        let len = self.length();
        let d = if len > 0.0 { distance.rem_euclid(len) } else { distance };
        let s = self.segments.iter().rev().find(|s| s.start <= d).or(self.segments.first())?;
        let t = s.param_at(d);
        Some((s.eval(t), s.tangent(t)))
    }

    /// What the game's sampling by distance (`0x344D10` → `0x344B10`) gives
    /// `distance` cm along it, in its arithmetic: the point P(t), the
    /// tangent P′(t) (by t, not by distance) and P″(t) × dt/ds (once: the
    /// chain rule's other terms left out), t = the segment's arc cubic at
    /// the distance into it. The SplineModifier keeps all three
    /// (`+0xA0`, `+0xB0`, `+0xC0`) for its rail motion (`0x3597C0`).
    pub fn motion_at_distance(&self, distance: f32) -> Option<(Vec3, Vec3, Vec3)> {
        let len = self.length();
        let d = if len > 0.0 { distance.rem_euclid(len) } else { distance };
        let s = self.segments.iter().rev().find(|s| s.start <= d).or(self.segments.first())?;
        let x = d - s.start;
        let [a, b, c, _] = s.arc;
        let t = s.param_at(d);
        let dt_ds = ((a * x * 3.0 + b) + b) * x + c;
        let [d0, c1, c2, c3] = s.coeffs;
        // The rows (t³, t², t, 1) times a vector, summed as the VU0's
        // multiply-accumulate sums them.
        let rows = |w: [f32; 4]| -> Vec3 { std::array::from_fn(|k| ((c3[k] * w[0] + c2[k] * w[1]) + c1[k] * w[2]) + d0[k] * w[3]) };
        let t2 = t * t;
        let point = rows([t2 * t, t2, t, 1.0]);
        let tangent = rows([t2 * 3.0, t + t, 1.0, 0.0]);
        let second = rows([t * 6.0, 2.0, 0.0, 0.0]).map(|v| v * dt_ds);
        Some((point, tangent, second))
    }
}

pub fn parse(data: &[u8]) -> Result<Spline> {
    let mut r = Reader::new(data, FORMAT);
    let w0 = r.u32_le()?;
    let bounds_min = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
    let bounds_max = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
    let w1 = r.u32_le()?;
    let count = r.u32_le()? as usize;
    let words = [w0, w1, r.u32_le()?, r.u32_le()?, r.u32_le()?];
    if HEADER + count * SEGMENT != data.len() {
        return Err(bad(FORMAT, format!("{count} segments do not fill {} bytes", data.len())));
    }
    let mut segments = Vec::with_capacity(count);
    for i in 0..count {
        r.seek(HEADER + i * SEGMENT + 0x0C)?;
        let length = r.f32_le()?;
        // Stored highest power first, each as (x, y, z, w).
        let mut coeffs = [[0.0; 3]; 4];
        for k in 0..4 {
            coeffs[3 - k] = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
            r.f32_le()?;
        }
        let arc = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
        r.seek(HEADER + i * SEGMENT + 0x6C)?;
        let lo = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        let hi = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        let start = r.f32_le()?;
        segments.push(Segment { coeffs, length, arc, start, bounds: (lo, hi) });
    }
    Ok(Spline { bounds_min, bounds_max, segments, words })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_a_segment() {
        let mut d = vec![0u8; HEADER + SEGMENT];
        d[32..36].copy_from_slice(&1u32.to_le_bytes());
        let put = |d: &mut Vec<u8>, at: usize, v: [f32; 4]| {
            for (k, x) in v.iter().enumerate() {
                d[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
            }
        };
        let seg = HEADER;
        put(&mut d, seg + 0x10 + 16 * 2, [10.0, 0.0, 0.0, 0.0]); // b: t
        put(&mut d, seg + 0x10 + 16 * 3, [1.0, 2.0, 3.0, 1.0]); // a: constant
        let s = parse(&d).unwrap();
        assert_eq!(s.segments[0].eval(0.0), [1.0, 2.0, 3.0]);
        assert_eq!(s.segments[0].eval(0.5), [6.0, 2.0, 3.0]);
        assert!(parse(&d[..HEADER + 10]).is_err());
    }
}
