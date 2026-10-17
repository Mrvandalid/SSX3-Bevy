//! The game's riding data, read from its memory (`docs/code/physics.md`):
//! the surface records, the speed curves and the speed-cap table. Values are
//! as the game holds them at run time (PAL 1.0, a Snow Jam race).

/// A piecewise-linear curve of four (x, y) points, held flat past both ends,
/// evaluated as the game does.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Curve(pub [(f32, f32); 4]);

impl Curve {
    pub fn at(&self, x: f32) -> f32 {
        let p = &self.0;
        let lerp = |a: (f32, f32), b: (f32, f32)| a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0);
        if x > p[1].0 {
            if x <= p[2].0 {
                lerp(p[1], p[2])
            } else if x <= p[3].0 {
                lerp(p[2], p[3])
            } else {
                p[3].1
            }
        } else if x < p[0].0 {
            p[0].1
        } else {
            lerp(p[0], p[1])
        }
    }
}

/// One surface type's record (`Rider+0x438` indexes them; the terrain
/// patches' surface type). Speeds in km/h, lengths in cm, angles in degrees.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Surface {
    /// Gravity along −Z (cm/s²).
    pub gravity: f32,
    /// Which row of the speed-cap table: −1 powder, 0 snow, 1 faster.
    pub speed_row: f32,
    /// The side grip's strength.
    pub side_grip: f32,
    /// The edge's angle at full lean.
    pub edge_angle: f32,
    /// Higher than this above the ground, the board leaves it.
    pub leave_height: f32,
    /// The spring's two lengths, times the model's scale.
    pub spring: [f32; 2],
    pub damping: f32,
    /// The skating push's target speed and its gain.
    pub push_speed: f32,
    pub push_gain: f32,
    /// The turn's grip across the fall line: gain and floor.
    pub grip: [f32; 2],
    /// How much a light lean adds to the turn.
    pub turn: f32,
    /// How the turn's grip grows with speed².
    pub grip_growth: f32,
    /// The rate at which the board turns its up to the ground (/s).
    pub align_rate: f32,
    /// Landing (`air_touchdown`): the share of the speed into the ground
    /// taken away, and the most of it (cm/s) that may remain.
    pub land: [f32; 2],
    /// Forward friction (/s) by forward speed (km/h).
    pub friction: Curve,
}

/// Surfaces 2, 3 and 13: powder, where the board sinks in.
pub fn is_powder(surface: u16) -> bool {
    matches!(surface, 2 | 3 | 13)
}

/// The record for a surface type; unknown types ride as snow.
pub fn surface(kind: u16) -> &'static Surface {
    SURFACES.get(usize::from(kind)).unwrap_or(&SURFACES[0])
}

/// cm/s to km/h.
pub const KMH: f32 = 0.036;

/// The heading the board aims inside its travel, in degrees per unit of
/// lean, by speed (km/h).
/// The pitch's aim on powder by the speed (km/h; ground step 14, the curve
/// at `gp−0x1FC8`, built by the static constructor `0x315748`).
pub const PITCH_POWDER: Curve = Curve([(0.0, 0.2), (40.5176, 0.805553), (50.9451, 0.356078), (120.0, 0.250163)]);
pub const TURN_DEGREES: Curve = Curve([(0.0, 40.9596), (20.8278, 10.0), (50.0837, 10.0), (120.0, 10.0)]);
/// The turn's gain by speed.
pub const TURN_GAIN: Curve = Curve([(0.0, 1.06141), (20.6548, 1.1026), (68.0, 1.02288), (120.0, 1.0)]);
/// The side grip's curve by forward speed.
pub const SIDE_GRIP: Curve = Curve([(0.0, 1.75079), (49.3754, 1.73486), (79.9712, 1.75106), (120.0, 0.885143)]);
/// The edge angle's low and high ends by speed, blended by the edging stat.
pub const EDGE_LOW: Curve = Curve([(0.0, 0.80397), (40.0975, 0.764116), (90.9056, 0.765603), (120.0, 0.700026)]);
pub const EDGE_HIGH: Curve = Curve([(0.0, 0.951111), (45.6113, 0.952905), (100.227, 0.950553), (120.0, 0.903347)]);

/// The speed cap (km/h): `[stat end][row][boost level][upright, crouched]`,
/// rows powder, snow, faster (`rider_speed_cap`).
pub const CAP_TABLE: [[[[f32; 2]; 4]; 3]; 2] = [
    [[[70.0, 75.0], [75.0, 80.0], [80.0, 85.0], [90.0, 95.0]], [[79.0, 84.0], [84.0, 89.0], [89.0, 94.0], [99.0, 104.0]], [[90.0, 95.0], [95.0, 100.0], [100.0, 105.0], [110.0, 115.0]]],
    [[[75.0, 80.0], [80.0, 85.0], [85.0, 90.0], [95.0, 100.0]], [[84.0, 89.0], [89.0, 94.0], [94.0, 99.0], [104.0, 109.0]], [[95.0, 100.0], [100.0, 105.0], [105.0, 110.0], [115.0, 120.0]]],
];

/// The ground speed cap's target (cm/s) on `surface` at `crouch` (0–1) and
/// boost level 0–3, for a rider whose speed stat
/// ([`crate::stats::Stats::speed`]) is `stat`.
pub fn cap_target(surface: &Surface, crouch: f32, boost_level: usize, stat: f32) -> f32 {
    cap_blend(surface.speed_row, crouch, boost_level, stat)
}

/// The speed cap's target (cm/s) off the ground, on a rail: the game takes
/// the fastest row, crouched (`rider_speed_cap` outside physics mode 0).
pub fn cap_off_ground(boost_level: usize, stat: f32) -> f32 {
    cap_blend(1.0, 1.0, boost_level, stat)
}

/// `rider_speed_cap` (`0x11B3F8`) in the EE's arithmetic: the row's weight
/// w (the surface's row, or 1 off the ground) between the table's rows, the
/// crouch c between its columns, ((a₀(1 − w)(1 − c) + b₀w(1 − c)) + a₁(1 −
/// w)c) + b₁wc for each end of the stat, then the stat's blend
/// (`0x11B5A4`), × 27.777779 (gp−0x79CC). The stat is taken as (s + 1) − 1.
fn cap_blend(speed_row: f32, crouch: f32, boost_level: usize, stat: f32) -> f32 {
    use crate::fpu::{fadd, fsub, mul};
    let stat = fsub(fadd(stat, 1.0), 1.0);
    let (row, w) = if 0.0 < speed_row { (1, speed_row) } else { (0, fadd(speed_row, 1.0)) };
    let (up, rest) = (fsub(1.0, crouch), fsub(1.0, w));
    let (f7, f6, f5, f4) = (mul(w, crouch), mul(w, up), mul(rest, crouch), mul(rest, up));
    let at = |end: usize| {
        let (a, b) = (CAP_TABLE[end][row][boost_level], CAP_TABLE[end][row + 1][boost_level]);
        fadd(fadd(fadd(mul(f4, a[0]), mul(f6, b[0])), mul(f5, a[1])), mul(f7, b[1]))
    };
    mul(fadd(mul(stat, at(1)), mul(fsub(1.0, stat), at(0))), 27.777_779)
}

/// The surface records 0–18.
pub const SURFACES: [Surface; 19] = [
    // 0
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 3.499604, edge_angle: 45.002556, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.00103, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (30.0, 0.05), (80.0, 0.116666), (120.0, 0.133333)]) },
    // 1
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 1.9999965, edge_angle: 50.0011, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.85011, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (67.0, 0.14641), (101.0, 0.413075), (120.0, 0.900004)]) },
    // 2
    Surface { gravity: 1151.3116, speed_row: -1.0, side_grip: 4.4999876, edge_angle: 39.997746, leave_height: 30.034382, spring: [20.045794, 50.003433], damping: 2.2999163, push_speed: 40.49707, push_gain: 0.5000064, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [0.6428906, 1474.5828], friction: Curve([(0.0, 0.012039), (28.0, 0.133334), (83.0, 0.266667), (120.0, 0.316667)]) },
    // 3
    Surface { gravity: 999.1353, speed_row: -1.0, side_grip: 3.5005493, edge_angle: 45.00006, leave_height: 40.075283, spring: [29.574396, 59.989635], damping: 2.3043401, push_speed: 29.996546, push_gain: 0.50002646, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [0.5048795, 1445.3982], friction: Curve([(0.0, 0.011993), (25.0, 0.133337), (81.0, 0.266671), (120.0, 0.350004)]) },
    // 4
    Surface { gravity: 1350.9349, speed_row: 1.0, side_grip: 1.5003844, edge_angle: 29.99914, leave_height: 2.0092037, spring: [0.5, 2.1867816], damping: 4.0524116, push_speed: 64.02389, push_gain: 3.0004663, grip: [1.1, 0.1], turn: 1.0, grip_growth: 36.62704, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.00385), (18.0, 0.070517), (82.0, 0.070517), (120.0, 0.070517)]) },
    // 5
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 1.0001531, edge_angle: 55.091454, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.85011, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (67.0, 0.14641), (101.0, 0.413075), (120.0, 0.900004)]) },
    // 6
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 1.0001531, edge_angle: 55.091454, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.85011, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (67.0, 0.14641), (101.0, 0.413075), (120.0, 0.900004)]) },
    // 7
    Surface { gravity: 1299.373, speed_row: 0.0, side_grip: 0.115, edge_angle: 14.925896, leave_height: 2.0565615, spring: [0.5, 1.5185759], damping: 30.0, push_speed: 60.039776, push_gain: 0.5023431, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0566666), (50.0, 0.0566666), (80.6, 0.123333), (120.0, 0.123333)]) },
    // 8
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 1.0001531, edge_angle: 55.091454, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.85011, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (67.0, 0.14641), (101.0, 0.413075), (120.0, 0.900004)]) },
    // 9
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 1.0001531, edge_angle: 55.091454, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.85011, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (67.0, 0.14641), (101.0, 0.413075), (120.0, 0.900004)]) },
    // 10
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 1.0001531, edge_angle: 55.091454, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.85011, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (67.0, 0.14641), (101.0, 0.413075), (120.0, 0.900004)]) },
    // 11
    Surface { gravity: 1350.9349, speed_row: 1.0, side_grip: 1.5003844, edge_angle: 29.99914, leave_height: 2.0092037, spring: [0.5, 2.1867816], damping: 4.0524116, push_speed: 64.02389, push_gain: 3.0004663, grip: [1.1, 0.1], turn: 1.0, grip_growth: 36.62704, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.00385), (18.0, 0.070517), (82.0, 0.070517), (120.0, 0.070517)]) },
    // 12
    Surface { gravity: 1300.8503, speed_row: 0.0, side_grip: 1.0001531, edge_angle: 55.091454, leave_height: 2.742038, spring: [0.5, 2.504172], damping: 5.005757, push_speed: 51.85011, push_gain: 2.0011878, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.0), (67.0, 0.14641), (101.0, 0.413075), (120.0, 0.900004)]) },
    // 13
    Surface { gravity: 997.9799, speed_row: -1.0, side_grip: 3.1581662, edge_angle: 52.506832, leave_height: 18.860273, spring: [29.275131, 59.77236], damping: 2.974611, push_speed: 36.164536, push_gain: 0.012, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.017), (67.0, 0.256667), (97.0, 0.756667), (120.0, 1.67)]) },
    // 14
    Surface { gravity: 980.0, speed_row: 0.0, side_grip: 1.0, edge_angle: 58.3, leave_height: 20.0, spring: [10.0, 20.0], damping: 30.0, push_speed: 52.5, push_gain: 2.2, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.004), (40.0, 0.017), (80.0, 0.04), (120.0, 0.07)]) },
    // 15
    Surface { gravity: 980.0, speed_row: 0.0, side_grip: 1.0, edge_angle: 58.3, leave_height: 20.0, spring: [10.0, 20.0], damping: 30.0, push_speed: 52.5, push_gain: 2.2, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.004), (40.0, 0.017), (80.0, 0.04), (120.0, 0.07)]) },
    // 16
    Surface { gravity: 980.0, speed_row: 0.0, side_grip: 1.0, edge_angle: 58.3, leave_height: 20.0, spring: [10.0, 20.0], damping: 30.0, push_speed: 52.5, push_gain: 2.2, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.004), (40.0, 0.017), (80.0, 0.04), (120.0, 0.07)]) },
    // 17
    Surface { gravity: 980.0, speed_row: 0.0, side_grip: 1.0, edge_angle: 58.3, leave_height: 20.0, spring: [10.0, 20.0], damping: 30.0, push_speed: 52.5, push_gain: 2.2, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.004), (40.0, 0.017), (80.0, 0.04), (120.0, 0.07)]) },
    // 18
    Surface { gravity: 980.0, speed_row: 0.0, side_grip: 1.0, edge_angle: 58.3, leave_height: 20.0, spring: [10.0, 20.0], damping: 30.0, push_speed: 52.5, push_gain: 2.2, grip: [1.1, 0.1], turn: 1.0, grip_growth: 27.0, align_rate: 20.0, land: [1.0, 0.0], friction: Curve([(0.0, 0.004), (40.0, 0.017), (80.0, 0.04), (120.0, 0.07)]) },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_interpolate_and_hold_their_ends() {
        let c = Curve([(0.0, 0.0), (30.0, 0.05), (80.0, 0.116666), (120.0, 0.133333)]);
        assert_eq!(c.at(-5.0), 0.0);
        assert!((c.at(15.0) - 0.025).abs() < 1e-6);
        assert!((c.at(55.0) - 0.083333336).abs() < 1e-5);
        assert_eq!(c.at(200.0), 0.133333);
    }

    #[test]
    fn the_snow_cap_is_the_measured_one() {
        // Measured with no input: 22.07–22.18 m/s.
        let cap = cap_target(surface(0), 0.0, 0, crate::stats::Stats::default().speed());
        assert!((cap - 2207.07).abs() < 0.1, "{cap}");
        assert!(cap_target(surface(2), 0.0, 0, crate::stats::Stats::default().speed()) < cap);
        assert!(cap_target(surface(0), 1.0, 0, crate::stats::Stats::default().speed()) > cap);
    }
}
