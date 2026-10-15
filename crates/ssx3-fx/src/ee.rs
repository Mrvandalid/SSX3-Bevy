//! The EE's arithmetic where the effects need it: every operation rounded
//! toward zero (as `ssx3_rider::fpu`, which depends on this crate), and the
//! game's sin in that arithmetic.

fn chop(v: f64) -> f32 {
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

/// `a ÷ b` as the EE computes it (rounded toward zero).
pub fn div(a: f32, b: f32) -> f32 {
    let r = chop(f64::from(a) / f64::from(b));
    // The double's quotient may round up onto a single: step back if the
    // product passes the dividend (exact in a double).
    if r.is_finite() && r != 0.0 && (f64::from(r) * f64::from(b)).abs() > f64::from(a).abs() { f32::from_bits(r.to_bits() - 1) } else { r }
}

/// The game's sin (`math_sin`, `0x31BA28`; `docs/code/system.md`): x
/// brought within π/4 of n·π/2 (n = x × 2/π ± 0.5, truncated), the odd
/// polynomial on even n and the even one on odd n, negated when n has bit
/// 1 (gp−0x2EB0 … −0x2E90), in the EE's arithmetic.
pub fn sin(x: f32) -> f32 {
    let k = mul(x, 0.636_619_75);
    let n = (if x < 0.0 { sub(k, 0.5) } else { add(k, 0.5) }) as i32;
    let r = sub(x, mul(n as f32, 1.570_796_4));
    let r2 = mul(r, r);
    let v = if n & 1 != 0 {
        let p = add(mul(r2, 2.480_159_1e-5), -1.388_889e-3);
        let p = add(mul(p, r2), 4.166_666_8e-2);
        let p = add(mul(p, r2), -0.5);
        add(mul(p, r2), 1.0)
    } else {
        let p = add(mul(r2, 2.755_732_3e-6), -1.984_127_3e-4);
        let p = add(mul(p, r2), 8.333_334e-3);
        let p = add(mul(p, r2), -0.166_666_67);
        add(mul(mul(p, r2), r), r)
    };
    if n & 2 != 0 { -v } else { v }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_is_near_the_sine() {
        for k in -700..700 {
            let x = k as f32 * 0.01;
            assert!((sin(x) - x.sin()).abs() < 2e-6, "{x}");
        }
    }
}
