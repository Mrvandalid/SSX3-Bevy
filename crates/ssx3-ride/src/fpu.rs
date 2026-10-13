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

/// `a − b` lane by lane, as the VU0's `vsub` takes it.
pub fn sub3(a: glam::Vec3, b: glam::Vec3) -> glam::Vec3 {
    glam::Vec3::new(sub(a.x, b.x), sub(a.y, b.y), sub(a.z, b.z))
}

/// `v × s` lane by lane, as the VU0's `vmulx` takes it.
pub fn scale3(v: glam::Vec3, s: f32) -> glam::Vec3 {
    glam::Vec3::new(mul(v.x, s), mul(v.y, s), mul(v.z, s))
}

/// `a · b` as the VU0 sums it in `ride_ground_step` (`vmul`, then the
/// lanes added in the accumulator: x + y, then z; the w lanes' product is
/// 0), each step rounded toward zero.
pub fn dot3(a: glam::Vec3, b: glam::Vec3) -> f32 {
    let p = glam::Vec3::new(mul(a.x, b.x), mul(a.y, b.y), mul(a.z, b.z));
    add(add(p.x, p.y), p.z)
}

/// An unsigned word as a float (rounded toward zero).
pub fn from_u32(v: u32) -> f32 {
    chop(f64::from(v))
}

/// `v` through a pad's 6-bit field as the EE packs it: (int)(v × 31), cut
/// toward zero, its low six bits, read back signed × 1/31 (`gp−0x75F4`, as
/// `state_ride_input` reads its fields, `0x131620`), so a full field is
/// 0.99999994, not 1.
pub fn pad_field(v: f32) -> f32 {
    let field = (mul(v, 31.0) as i32) & 0x3F;
    mul((if field >= 32 { field - 64 } else { field }) as f32, 0.032_258_064)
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

/// The game's asin (`math_asin`, `0x31BBF0`), the same series as
/// [`atan`]'s: within ±0.70710677 x + x · u p′(u) with u = x² (p′ the
/// series less its 1); beyond, ±π/2 ∓ √u p(u) with u = 1 − x². In the EE's
/// arithmetic, in the routine's order.
pub fn asin(x: f32) -> f32 {
    use std::f32::consts::FRAC_PI_2;
    // gp+0xE08 … +0xE14, as `math_atan`'s.
    const C: [f32; 4] = [0.167_702_27, 0.067_658_51, 0.052_005_03, 0.054_984_73];
    let tail = |u: f32| {
        let p = add(C[2], mul(u, C[3]));
        let p = add(C[1], mul(u, p));
        mul(u, add(C[0], mul(u, p)))
    };
    // gp−0x2E68 and gp−0x2E60.
    let outer = |x: f32| {
        let u = sub(1.0, mul(x, x));
        mul(sqrt(u), add(tail(u), 1.0))
    };
    if x < -0.707_106_77 {
        add(outer(x), -FRAC_PI_2)
    } else if 0.707_106_77 < x {
        sub(FRAC_PI_2, outer(x))
    } else {
        add(mul(tail(mul(x, x)), x), x)
    }
}

/// The game's sin (`math_sin`, `0x31BA28`): x brought within π/4 of n·π/2
/// (n = x × 2/π ± 0.5, truncated), then on even n the odd polynomial and on
/// odd n the even one (the cosine's), negated when n has bit 1 (gp−0x2EB0
/// … −0x2E90). In the EE's arithmetic, in the routine's order.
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
        for i in -100..=100 {
            let x = i as f32 * 0.01;
            assert!((super::asin(x) - x.asin()).abs() < 1.3e-5, "{x}");
            assert!((super::sin(x * 7.0) - (x * 7.0).sin()).abs() < 1e-6, "{x}");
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
