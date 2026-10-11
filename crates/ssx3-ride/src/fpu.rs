//! The EE's floating point rounds toward zero (the console's FPU knows no
//! other mode, and PCSX2 keeps it: "Chop/Zero"). Where a result hangs on
//! the last bits, as in packing a huge random number into a 6-bit field,
//! the port rounds the same way.

/// `v` rounded toward zero to single precision.
pub fn chop(v: f64) -> f32 {
    let r = v as f32;
    if r != 0.0 && f64::from(r).abs() > v.abs() { f32::from_bits(r.to_bits() - 1) } else { r }
}

/// `a × b` as the EE computes it.
pub fn mul(a: f32, b: f32) -> f32 {
    chop(f64::from(a) * f64::from(b))
}

/// `a + b` as the EE computes it.
pub fn add(a: f32, b: f32) -> f32 {
    chop(f64::from(a) + f64::from(b))
}

/// `a − b` as the EE computes it.
pub fn sub(a: f32, b: f32) -> f32 {
    chop(f64::from(a) - f64::from(b))
}

/// `a ÷ b` as the EE computes it.
pub fn div(a: f32, b: f32) -> f32 {
    chop(f64::from(a) / f64::from(b))
}

/// `√a` as the EE (and VU0's `vsqrt`, `vrsqrt`) computes it.
pub fn sqrt(a: f32) -> f32 {
    chop(f64::from(a).sqrt())
}

/// `a + b` lane by lane, as the VU0's `vadd` (and the EE's `add.s`) sums
/// them.
pub fn add3(a: glam::Vec3, b: glam::Vec3) -> glam::Vec3 {
    glam::Vec3::new(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z))
}

/// `v × s` lane by lane, as the VU0's `vmulx` takes it.
pub fn scale3(v: glam::Vec3, s: f32) -> glam::Vec3 {
    glam::Vec3::new(mul(v.x, s), mul(v.y, s), mul(v.z, s))
}

/// An unsigned word as a float (rounded toward zero).
pub fn from_u32(v: u32) -> f32 {
    chop(f64::from(v))
}

/// `v` through a pad's 6-bit field as the EE packs it: (int)(v × 31), cut
/// toward zero, its low six bits, read back signed / 31.
pub fn pad_field(v: f32) -> f32 {
    let field = (mul(v, 31.0) as i32) & 0x3F;
    (if field >= 32 { field - 64 } else { field }) as f32 / 31.0
}

#[cfg(test)]
mod tests {
    #[test]
    fn chops_toward_zero() {
        let v = 1.0 + 1e-9;
        assert_eq!(super::chop(v), 1.0);
        assert_eq!(super::chop(-v), -1.0);
        // 16,777,217 lies between two floats: nearest would round up to
        // ...218 (even), toward zero gives ...216.
        assert_eq!(super::from_u32(16_777_219), 16_777_218.0);
        assert_eq!(super::from_u32(16_777_217), 16_777_216.0);
    }
}
