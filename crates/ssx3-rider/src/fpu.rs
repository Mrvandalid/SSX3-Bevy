//! The EE's floating point rounds toward zero (the console's FPU knows no
//! other mode, and PCSX2 keeps it: "Chop/Zero"). Where a result hangs on
//! the last bits, as in packing a huge random number into a 6-bit field,
//! the port rounds the same way.

/// `v` rounded toward zero to single precision.
pub fn chop(v: f64) -> f32 {
    let r = v as f32;
    if r != 0.0 && f64::from(r).abs() > v.abs() { f32::from_bits(r.to_bits() - 1) } else { r }
}

/// The console's (and PCSX2's: DAZ, FTZ) treatment of a denormal: zero,
/// its sign kept.
fn flush(v: f32) -> f32 {
    if v.abs() < f32::MIN_POSITIVE { 0.0f32.copysign(v) } else { v }
}

/// `s + e` (s the double nearest a sum, e what it left out) rounded toward
/// zero to single precision: exact however far apart the operands' binades
/// lie (a double's sum alone loses an operand 30 binades below the other,
/// where single precision rounding toward zero still steps down).
fn chop_sum(s: f64, e: f64) -> f32 {
    let r = s as f32;
    let rf = f64::from(r);
    let over = if rf != s { rf.abs() > s.abs() } else { e != 0.0 && (e < 0.0) != (s < 0.0) };
    flush(if r != 0.0 && over { f32::from_bits(r.to_bits() - 1) } else { r })
}

/// `a × b` as the EE computes it.
pub fn mul(a: f32, b: f32) -> f32 {
    flush(chop(f64::from(flush(a)) * f64::from(flush(b))))
}

/// `a + b` as the VU0 (and, past the operands' alignment, the EE: [`fadd`])
/// computes it, rounded toward zero.
pub fn add(a: f32, b: f32) -> f32 {
    let (a, b) = (f64::from(flush(a)), f64::from(flush(b)));
    let s = a + b;
    let bb = s - a;
    chop_sum(s, (a - (s - bb)) + (b - bb))
}

/// `a − b` as the VU0 computes it ([`add`]).
pub fn sub(a: f32, b: f32) -> f32 {
    add(a, -b)
}

/// `a ÷ b` rounded toward zero.
pub fn div(a: f32, b: f32) -> f32 {
    let (a, b) = (flush(a), flush(b));
    let r = chop(f64::from(a) / f64::from(b));
    // The double's quotient may round up onto a single: step back if the
    // product passes the dividend (exact in a double).
    let back = r.is_finite() && r != 0.0 && (f64::from(r) * f64::from(b)).abs() > f64::from(a).abs();
    flush(if back { f32::from_bits(r.to_bits() - 1) } else { r })
}

/// `√a` rounded toward zero (the VU0's `vsqrt`, `vrsqrt`).
pub fn sqrt(a: f32) -> f32 {
    let a = flush(a);
    let r = chop(f64::from(a).sqrt());
    let back = r != 0.0 && f64::from(r) * f64::from(r) > f64::from(a);
    if back { f32::from_bits(r.to_bits() - 1) } else { r }
}

/// The smaller operand of an EE `add.s`/`sub.s` as PCSX2 feeds it
/// (`FPU_ADD_SUB`): its low (exponent difference − 1) bits cleared, or only
/// its sign kept 25 or more binades below the other.
fn ee_operands(a: f32, b: f32) -> (f32, f32) {
    let ea = (a.to_bits() >> 23 & 0xFF) as i32;
    let eb = (b.to_bits() >> 23 & 0xFF) as i32;
    let cut = |v: f32, d: i32| if d >= 25 { f32::from_bits(v.to_bits() & 0x8000_0000) } else { f32::from_bits(v.to_bits() & (u32::MAX << (d - 1))) };
    let d = ea - eb;
    if d > 0 {
        (a, cut(b, d))
    } else if d < 0 {
        (cut(a, -d), b)
    } else {
        (a, b)
    }
}

/// `a + b` as the EE's `add.s` computes it.
pub fn fadd(a: f32, b: f32) -> f32 {
    let (a, b) = ee_operands(a, b);
    add(a, b)
}

/// `a − b` as the EE's `sub.s` computes it.
pub fn fsub(a: f32, b: f32) -> f32 {
    let (a, b) = ee_operands(a, b);
    sub(a, b)
}

/// `a ÷ b` as the EE's `div.s` computes it.
pub fn fdiv(a: f32, b: f32) -> f32 {
    flush(flush(a) / flush(b))
}

/// `√a` as the VU0's `vsqrt` computes it.
pub fn vsqrt(a: f32) -> f32 {
    sqrt(a)
}

/// `√a` as the EE's `sqrt.s` computes it.
pub fn fsqrt(a: f32) -> f32 {
    flush(a).sqrt()
}

/// The game's sine and cosine together (`math_sincos`, `0x31B918`): x
/// brought within π/4 of n·π/2 as [`sin`] does, the odd polynomial's
/// sine s of the rest and √(1 − s²) its cosine, then swapped and negated
/// by n's low two bits (gp−0x2EC8 … −0x2EBC). In the EE's arithmetic.
pub fn sincos(x: f32) -> (f32, f32) {
    let k = mul(x, 0.636_619_75);
    let n = (if x < 0.0 { fsub(k, 0.5) } else { fadd(k, 0.5) }) as i32;
    let r = fsub(x, mul(n as f32, 1.570_796_4));
    let r2 = mul(r, r);
    let p = fadd(mul(r2, 2.755_732_3e-6), -1.984_127_3e-4);
    let p = fadd(mul(p, r2), 8.333_334e-3);
    let p = fadd(mul(p, r2), -0.166_666_67);
    let s = mul(fadd(mul(p, r2), 1.0), r);
    let c = fsqrt(fsub(1.0, mul(s, s)));
    match n & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// `1 ÷ a` as the VU0's `vdiv Q, vf0w, …` computes it. The VU has no
/// infinity: a quotient by zero is the largest float, with the operands'
/// sign (PCSX2's `VU_DIV`, its D flag set).
pub fn vrecip(a: f32) -> f32 {
    if flush(a) == 0.0 { f32::MAX.copysign(a) } else { div(1.0, a) }
}

/// `1 ÷ √a` as the VU0's `vrsqrt Q, vf0w, …` computes it (PCSX2: the
/// root, then the quotient, each rounded toward zero; of zero, the largest
/// float, as [`vrecip`]: so a zero vector "normalised" stays zero, as the
/// landing search's direction from a standstill does).
pub fn vrsqrt(a: f32) -> f32 {
    let r = sqrt(a);
    if r == 0.0 { f32::MAX } else { div(1.0, r) }
}

/// A vector's length as the game takes it: the VU0's dot product, then
/// `vsqrt`.
pub fn vlen(a: glam::Vec3) -> f32 {
    vsqrt(dot3(a, a))
}

/// `a × b` as the VU0's `vopmula`/`vopmsub` pair computes it: each lane's
/// first product in the accumulator, the second taken from it.
pub fn cross3(a: glam::Vec3, b: glam::Vec3) -> glam::Vec3 {
    glam::Vec3::new(sub(mul(a.y, b.z), mul(b.y, a.z)), sub(mul(a.z, b.x), mul(b.z, a.x)), sub(mul(a.x, b.y), mul(b.x, a.y)))
}

/// A speed curve evaluated as the game's inline code does: within a
/// stretch y₀ + ((y₁ − y₀) × (x − x₀)) / (x₁ − x₀), in the EE's arithmetic.
pub fn curve(p: &[(f32, f32); 4], x: f32) -> f32 {
    let lerp = |a: (f32, f32), b: (f32, f32)| fadd(a.1, fdiv(mul(fsub(b.1, a.1), fsub(x, a.0)), fsub(b.0, a.0)));
    if p[1].0 < x {
        if p[2].0 < x {
            if p[3].0 < x { p[3].1 } else { lerp(p[2], p[3]) }
        } else {
            lerp(p[1], p[2])
        }
    } else if x < p[0].0 {
        p[0].1
    } else {
        lerp(p[0], p[1])
    }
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

/// r ⊗ q as the VU0 multiplies quaternions (`rider_rotate`,
/// `quat_rotate_between`, `air_orient`): xyz = (r q.w + q r.w) + r × q
/// (`vmulaw`, `vmaddaw`, then `vmaddw` of the `vopmula`/`vopmsub` cross),
/// w = ((r.w q.w − r.x q.x) − r.y q.y) − r.z q.z (`vsubax`, `vmsubay`,
/// `vmsubz` of the lanes' products).
pub fn quat_mul(r: glam::Vec4, q: glam::Vec4) -> glam::Vec4 {
    let c = cross3(r.truncate(), q.truncate());
    let lane = |k: usize| add(add(mul(r[k], q.w), mul(q[k], r.w)), c[k]);
    let w = sub(sub(sub(mul(r.w, q.w), mul(r.x, q.x)), mul(r.y, q.y)), mul(r.z, q.z));
    glam::Vec4::new(lane(0), lane(1), lane(2), w)
}

/// `v` turned by q's inverse as `air_orient` takes it (`0x121BC0`): with
/// c = q × v and e = q × c, ((v − c q.w) − c q.w) + e + e, lane by lane in
/// the VU0's accumulator.
pub fn quat_unrotate(q: glam::Vec4, v: glam::Vec3) -> glam::Vec3 {
    let c = cross3(q.truncate(), v);
    let e = cross3(q.truncate(), c);
    let m = scale3(c, q.w);
    add3(add3(sub3(sub3(v, m), m), e), e)
}

/// `v` turned by q as the VU0 does it (`model_fk`, `rider_lean`,
/// `air_apply_rotation`): with c = q × v and e = q × c, (((v + c q.w) +
/// c q.w) + e) + e, lane by lane in the accumulator.
pub fn quat_rotate(q: glam::Vec4, v: glam::Vec3) -> glam::Vec3 {
    let c = cross3(q.truncate(), v);
    let e = cross3(q.truncate(), c);
    let m = scale3(c, q.w);
    add3(add3(add3(add3(v, m), m), e), e)
}

/// `quat_rotate_between` (`0x31B5F8`): q turned after by the shortest
/// rotation taking `a` onto `b`. The axis a × b over its length (`vsqrt`,
/// `vdiv`; none when the length is 0), the sine the length held to 0.99999
/// (gp−0x2ED8), the angle its asin, or π − it when a · b < 0; then
/// (axis × sin(angle/2), cos(angle/2)) ⊗ q ([`sincos`], [`quat_mul`]).
pub fn quat_rotate_between(q: glam::Vec4, a: glam::Vec3, b: glam::Vec3) -> glam::Vec4 {
    let c = cross3(a, b);
    let len = sqrt(dot3(c, c));
    if len == 0.0 {
        return q;
    }
    let axis = scale3(c, vrecip(len));
    let s = if 0.999_99 < len { 0.999_99 } else { len };
    let angle = if dot3(a, b) < 0.0 { fsub(std::f32::consts::PI, asin(s)) } else { asin(s) };
    let (sn, cs) = sincos(mul(angle, 0.5));
    quat_mul(glam::Vec4::new(mul(sn, axis.x), mul(sn, axis.y), mul(sn, axis.z), cs), q)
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
        let p = fadd(C[2], mul(u, C[3]));
        let p = fadd(C[1], mul(u, p));
        let p = fadd(C[0], mul(u, p));
        mul(fsqrt(u), fadd(mul(u, p), 1.0))
    };
    let xx = mul(x, x);
    if x < -1.0 {
        fadd(series(fdiv(1.0, fadd(xx, 1.0))), -FRAC_PI_2)
    } else if 1.0 < x {
        fsub(FRAC_PI_2, series(fdiv(1.0, fadd(xx, 1.0))))
    } else {
        let r = series(fdiv(xx, fadd(xx, 1.0)));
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
        let p = fadd(C[2], mul(u, C[3]));
        let p = fadd(C[1], mul(u, p));
        mul(u, fadd(C[0], mul(u, p)))
    };
    // gp−0x2E68 and gp−0x2E60.
    let outer = |x: f32| {
        let u = fsub(1.0, mul(x, x));
        mul(fsqrt(u), fadd(tail(u), 1.0))
    };
    if x < -0.707_106_77 {
        fadd(outer(x), -FRAC_PI_2)
    } else if 0.707_106_77 < x {
        fsub(FRAC_PI_2, outer(x))
    } else {
        fadd(mul(tail(mul(x, x)), x), x)
    }
}

/// The game's sin (`math_sin`, `0x31BA28`): x brought within π/4 of n·π/2
/// (n = x × 2/π ± 0.5, truncated), then on even n the odd polynomial and on
/// odd n the even one (the cosine's), negated when n has bit 1 (gp−0x2EB0
/// … −0x2E90). In the EE's arithmetic, in the routine's order.
pub fn sin(x: f32) -> f32 {
    let k = mul(x, 0.636_619_75);
    let n = (if x < 0.0 { fsub(k, 0.5) } else { fadd(k, 0.5) }) as i32;
    let r = fsub(x, mul(n as f32, 1.570_796_4));
    let r2 = mul(r, r);
    let v = if n & 1 != 0 {
        let p = fadd(mul(r2, 2.480_159_1e-5), -1.388_889e-3);
        let p = fadd(mul(p, r2), 4.166_666_8e-2);
        let p = fadd(mul(p, r2), -0.5);
        fadd(mul(p, r2), 1.0)
    } else {
        let p = fadd(mul(r2, 2.755_732_3e-6), -1.984_127_3e-4);
        let p = fadd(mul(p, r2), 8.333_334e-3);
        let p = fadd(mul(p, r2), -0.166_666_67);
        fadd(mul(mul(p, r2), r), r)
    };
    if n & 2 != 0 { -v } else { v }
}

/// The game's cos (`math_cos`, `0x31BB08`): [`sin`]'s reduction, the
/// even polynomial on even n and the odd one on odd n, negated when n + 1
/// has bit 1 (gp−0x2E8C … −0x2E6C). In the EE's arithmetic.
pub fn cos(x: f32) -> f32 {
    let k = mul(x, 0.636_619_75);
    let n = (if x < 0.0 { fsub(k, 0.5) } else { fadd(k, 0.5) }) as i32;
    let r = fsub(x, mul(n as f32, 1.570_796_4));
    let r2 = mul(r, r);
    let v = if n & 1 != 0 {
        let p = fadd(mul(r2, 2.755_732_3e-6), -1.984_127_3e-4);
        let p = fadd(mul(p, r2), 8.333_334e-3);
        let p = fadd(mul(p, r2), -0.166_666_67);
        fadd(mul(mul(p, r2), r), r)
    } else {
        let p = fadd(mul(r2, 2.480_159_1e-5), -1.388_889e-3);
        let p = fadd(mul(p, r2), 4.166_666_8e-2);
        let p = fadd(mul(p, r2), -0.5);
        fadd(mul(p, r2), 1.0)
    };
    if (n + 1) & 2 != 0 { -v } else { v }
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
    let t = atan(fdiv(y, x));
    if x < 0.0 {
        if 0.0 < y { fadd(t, PI) } else { fsub(t, PI) }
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
