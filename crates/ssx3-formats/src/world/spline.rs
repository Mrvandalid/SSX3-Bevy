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
}

impl Segment {
    pub fn eval(&self, t: f32) -> Vec3 {
        let [a, b, c, d] = self.coeffs;
        std::array::from_fn(|k| a[k] + t * (b[k] + t * (c[k] + t * d[k])))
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
        segments.push(Segment { coeffs, length });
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
