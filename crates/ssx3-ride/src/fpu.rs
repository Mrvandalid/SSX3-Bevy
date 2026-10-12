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

/// The game's atan (`math_atan`, `0x31BCF0`), a series rather than the
/// true atan (up to 1.27e-5 rad off): with u = x² / (1 + x²) (or
/// 1 / (1 + x²) beyond ±1), √u × p(u), p(u) = 1 + u(c₀ + u(c₁ + u(c₂ +
/// u c₃))), the arcsine series of x / √(1 + x²); beyond ±1 taken from ±π/2.
/// Each step in the EE's arithmetic, in the routine's order.
pub fn atan(x: f32) -> f32 {
    use std::f32::consts::FRAC_PI_2;
    // gp+0xE08 … +0xE14.
    const C: [f32; 4] = [0.167_702_27, 0.067_658_51, 0.052_005_03, 0.054_984_73];
    let series = |u: f32| {
        let p = add(C[2], mul(u, C[3]));
        let p = add(C[1], mul(u, p));
        let p = add(C[0], mul(u, p));
        mul(sqrt(u), add(mul(u, p), 1.0))
    };
    let xx = mul(x, x);
    if x < -1.0 {
        add(series(div(1.0, add(xx, 1.0))), -FRAC_PI_2)
    } else if 1.0 < x {
        sub(FRAC_PI_2, series(div(1.0, add(xx, 1.0))))
    } else {
        let r = series(div(xx, add(xx, 1.0)));
        if x < 0.0 { -r } else { r }
    }
}

/// atan2(y, x) as the game writes it inline around `math_atan` at every
/// call (`rider_heading` `0x140968`, `ai_steer`, `rider_place`, the input
/// machine's op 19 …): x = 0 gives y itself when y is 0, else ±π/2 (+ for
/// y ≥ 0); otherwise atan(y / x), and for x < 0 π added when y > 0,
/// taken away otherwise (so (0, −1) gives −π).
pub fn atan2(y: f32, x: f32) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    if x == 0.0 {
        return if y == 0.0 {
            y
        } else if 0.0 <= y {
            FRAC_PI_2
        } else {
            -FRAC_PI_2
        };
    }
    let t = atan(div(y, x));
    if x < 0.0 {
        if 0.0 < y { add(t, PI) } else { sub(t, PI) }
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn atan_is_the_games_series() {
        // Within the series' error of the true atan, on both sides of ±1.
        for i in -400..=400 {
            let x = i as f32 * 0.05;
            assert!((super::atan(x) - x.atan()).abs() < 1.3e-5, "{x}");
        }
        assert_eq!(super::atan(0.0), 0.0);
        assert_eq!(super::atan2(0.0, -1.0), -std::f32::consts::PI);
        assert_eq!(super::atan2(-1.0, 0.0), -std::f32::consts::FRAC_PI_2);
    }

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
