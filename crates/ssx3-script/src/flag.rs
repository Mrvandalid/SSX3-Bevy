//! Flags (native 12, `0x2FC6F0` → `0x34A8A0`, type 10; `docs/code/scripts.md`,
//! *Flags*): an instance's quad drawn as a grid that waves. Flags with the
//! same parameters share one grid (the manager's 15 slots, `0x34C010`),
//! built from the first one's quad (`0x34ACF0`), and every instance draws
//! it in its own place.

use glam::Vec3;

/// The columns of a flag's grid (`+0x64`).
pub const COLUMNS: usize = 8;

/// A flag's parameters (`0x34A750`; defaults `0x4FAF40`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FlagParams {
    /// Held at its first column (parameter 1, on by default), at its last
    /// (2); both, it's held at both ends.
    pub held_first: bool,
    pub held_last: bool,
    /// Its first row stays put (3).
    pub held_top: bool,
    /// Per wave: its phase speed (a turn a second; 4, 7, 10, 13), its
    /// amplitude (cm; 5, 8, 11, 14), its frequency along the flag (6, 9,
    /// 12, 15). Waves 0 and 1 run along the flag, 2 and 3 across it.
    pub speed: [f32; 4],
    pub amplitude: [f32; 4],
    pub frequency: [f32; 4],
    /// Where it droops (cm, model space) without wind (16–18) and in it
    /// (19–21), and how much of the wind it always feels (22).
    pub calm: Vec3,
    pub windy: Vec3,
    pub steady: f32,
    /// Its texture's scroll (a whole texture a second, u and v; 23, 24).
    pub scroll: [f32; 2],
    /// Parameter 25 (off by default; the group's byte `+0x03`,
    /// `flag_params` `0x34A750`): `flag_group_draw` (`0x34B478`) draws the
    /// group with ALPHA_1 mode 11 at FIX 0xFF, (Cs − Cd) × 1.99 + Cd, where
    /// it otherwise blends by the alpha (mode 5).
    pub fixed_blend: bool,
}

impl Default for FlagParams {
    fn default() -> Self {
        FlagParams {
            held_first: true,
            held_last: false,
            held_top: false,
            speed: [1.0; 4],
            amplitude: [25.0, 0.0, 0.0, 0.0],
            frequency: [1.0; 4],
            calm: Vec3::ZERO,
            windy: Vec3::ZERO,
            steady: 0.0,
            scroll: [0.0; 2],
            fixed_blend: false,
        }
    }
}

impl FlagParams {
    /// The rows of its grid (`0x34ACF0`): 5 if a wave across it is over
    /// 0.01 cm, else 2.
    pub fn rows(&self) -> usize {
        if self.amplitude[2] >= 0.01 || self.amplitude[3] >= 0.01 { 5 } else { 2 }
    }

    /// The share of the wind it feels: its steady share, the rest by the
    /// wind (0–1, the manager's `+0x10`).
    fn feel(&self, wind: f32) -> f32 {
        self.steady + wind * (1.0 - self.steady)
    }
}

/// One shared grid's state: the waves' phases (turns, random to start) and
/// the texture's scroll.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Flag {
    pub params: FlagParams,
    pub phases: [f32; 4],
    pub scroll: [f32; 2],
}

impl Flag {
    /// A tick (`0x34B2E0`, 1/60 s): each phase moves by its speed × the
    /// wind it feels, wrapping at a turn; the scroll by its speed.
    pub fn tick(&mut self, wind: f32) {
        let k = self.params.feel(wind);
        for (p, s) in self.phases.iter_mut().zip(self.params.speed) {
            *p += s / 60.0 * k;
            if *p >= 1.0 {
                *p -= 1.0;
            }
        }
        if self.params.scroll[0] > 0.001 || self.params.scroll[1] > 0.001 {
            for (o, s) in self.scroll.iter_mut().zip(self.params.scroll) {
                *o += s / 60.0;
                if *o > 1.0 {
                    *o -= 1.0;
                }
            }
        }
    }

    /// The grid now (`0x34B768`): `base` (rows × [`COLUMNS`], model space,
    /// row by row) moved by the waves. Each column moves by waves 0 and 1
    /// (out of the flag by the sine, along it by the running sum of the
    /// cosines, unless held at both ends) and the droop, all scaled by how
    /// far it is from where it's held; then each point by waves 2 and 3,
    /// across the flag.
    pub fn grid(&self, wind: f32, base: &[Vec3]) -> Vec<Vec3> {
        let p = &self.params;
        let rows = base.len() / COLUMNS;
        let k = p.feel(wind);
        let amp = p.amplitude.map(|a| a * k);
        let phase = self.phases.map(|f| -std::f32::consts::TAU * f);
        let both = p.held_first && p.held_last;
        let held = p.held_first || p.held_last;
        let wave = |w: usize, x: f32| (phase[w] + x * std::f32::consts::TAU * p.frequency[w]).sin_cos();
        let mut column = [Vec3::ZERO; COLUMNS];
        let (mut along0, mut along1) = (0.0, 0.0);
        for i in 0..COLUMNS {
            let x = i as f32 / (COLUMNS - 1) as f32;
            let mut c = i;
            let free = if !held {
                1.0
            } else if both {
                if x > 0.5 { 1.0 - x } else { x }
            } else {
                if p.held_last {
                    c = COLUMNS - 1 - i;
                }
                x
            };
            let (s0, c0) = wave(0, x);
            let (s1, c1) = wave(1, x);
            if !both {
                along0 += amp[0] * free * c0;
                along1 += amp[1] * free * c1;
            }
            column[c] = Vec3::new(amp[0] * free * s0 + amp[1] * free * s1, along0 + along1, 0.0) + (p.windy * k + p.calm * (1.0 - k)) * free;
        }
        let mut out = Vec::with_capacity(base.len());
        for j in 0..rows {
            let y = j as f32 / (rows - 1).max(1) as f32;
            for (i, col) in column.iter().enumerate() {
                let b = base[j * COLUMNS + i];
                if p.held_top && j == 0 {
                    out.push(b);
                    continue;
                }
                let x = i as f32 / (COLUMNS - 1) as f32;
                let (reach, free) = if both {
                    (x, if x > 0.5 { 1.0 - x } else { x })
                } else if p.held_last {
                    (1.0 - x, 1.0 - x)
                } else if held {
                    (x, x)
                } else {
                    (x, 1.0)
                };
                let mut q = b + *col;
                if reach > 0.0 {
                    let across = |w: usize| (phase[w] + (reach + y) * 0.5 * p.frequency[w] * std::f32::consts::TAU).sin_cos();
                    if amp[2] > 0.01 {
                        let (s, c) = across(2);
                        q += Vec3::new(amp[2] * free * s, amp[2] * (free + y) * 0.5 * c, amp[2] * y * s);
                    }
                    if amp[3] > 0.01 {
                        let (s, c) = across(3);
                        q += Vec3::new(amp[3] * free * s, amp[3] * (free + y) * 0.5 * c, amp[3] * (1.0 - y) * s);
                    }
                }
                out.push(q);
            }
        }
        out
    }
}

/// A flag's grid at rest, from its quad's corners `q` (and the same for
/// anything else carried at the corners, its UVs say): point (i, j) is
/// (q0 (1 − u) + q1 u) (1 − v) + (q2 (1 − u) + q3 u) v, u = i / 7, v =
/// j / (rows − 1) (`0x34ACF0`).
pub fn rest_grid<T>(q: [T; 4], rows: usize, lerp: impl Fn(T, T, f32) -> T) -> Vec<T>
where
    T: Copy,
{
    let mut out = Vec::with_capacity(rows * COLUMNS);
    for j in 0..rows {
        let v = j as f32 / (rows - 1).max(1) as f32;
        for i in 0..COLUMNS {
            let u = i as f32 / (COLUMNS - 1) as f32;
            out.push(lerp(lerp(q[0], q[1], u), lerp(q[2], q[3], u), v));
        }
    }
    out
}

/// A grid point as the grid mesh draws it (`cPS2GridMesh`, `0x385588`;
/// render-2.md, *The grid mesh*): stored as an i16 of the centimetres ×
/// 1.63835, truncated, and drawn × 20000 / 32768.
pub fn grid_position(p: Vec3) -> Vec3 {
    p.map(|v| f32::from((v * 1.638_35) as i32 as i16) / 32768.0 * 20000.0)
}

/// The grid's vertex colours (RGBA, 0–255 as the VIF unpacks them), from
/// the first flag's corner colours `q` (R, G, B, A in 0–1: the tail's 5-bit
/// channels / 31, `instance_read_quad` `0x37FEC0`): `flag_group_new`
/// (`0x34ACF0`) takes alpha 1 and R, G, B as `rest_grid` places its points
/// ((q0 (1 − u) + q1 u)(1 − v) + (q2 (1 − u) + q3 u) v); the grid mesh's
/// colour setter (`0x3855F0`) stores each × 32, truncated and held to 0–31,
/// the alpha bit set when A × 32 truncates to non-zero (RGBA 5551), which
/// the `UNPACK V4-5` expands × 8: 31 → 248, the alpha bit → 0x80.
pub fn grid_colours(q: [[f32; 4]; 4], rows: usize) -> Vec<[u8; 4]> {
    let five = |x: f32| ((x * 32.0) as i32).clamp(0, 31) as u8 * 8;
    let mut out = Vec::with_capacity(rows * COLUMNS);
    for j in 0..rows {
        let v = j as f32 / (rows - 1).max(1) as f32;
        for i in 0..COLUMNS {
            let u = i as f32 / (COLUMNS - 1) as f32;
            let at = |k: usize| (q[0][k] * (1.0 - u) + q[1][k] * u) * (1.0 - v) + (q[2][k] * (1.0 - u) + q[3][k] * u) * v;
            // Alpha 1.0: × 32 is not 0, so the bit is set.
            out.push([five(at(0)), five(at(1)), five(at(2)), 0x80]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grid mesh's 5551 colours: a 5-bit channel / 31 comes back as
    /// itself × 8 (31 → 248, × 1.94 under MODULATE), the alpha 0x80.
    #[test]
    fn a_grid_keeps_the_corners_five_bit_colours() {
        let c = |r: u8, g: u8, b: u8| [f32::from(r) / 31.0, f32::from(g) / 31.0, f32::from(b) / 31.0, 1.0];
        let out = grid_colours([c(31, 16, 0), c(31, 16, 0), c(5, 30, 1), c(5, 30, 1)], 2);
        assert_eq!(out[0], [248, 128, 0, 0x80]);
        assert_eq!(out[COLUMNS], [40, 240, 8, 0x80]);
    }

    /// Positions keep 1/1.63835 cm steps, drawn a hair short of their
    /// centimetres (20000 / 32768 × 1.63835 ≈ 0.99996).
    #[test]
    fn a_grid_point_is_held_to_the_meshs_steps() {
        let p = grid_position(Vec3::new(100.0, -100.0, 0.3));
        assert_eq!(p, Vec3::new(163.0 / 32768.0 * 20000.0, -163.0 / 32768.0 * 20000.0, 0.0));
    }

    /// Held at its first column, that column never moves; with no wind
    /// and no waves it droops by `calm` scaled by the distance along.
    #[test]
    fn a_held_flag_waves_from_its_staff() {
        let p = FlagParams { amplitude: [70.0, 0.0, 30.0, 30.0], steady: 0.6, windy: Vec3::new(-210.0, 0.0, 0.0), ..FlagParams::default() };
        let base = rest_grid([Vec3::ZERO, Vec3::new(0.0, 300.0, 0.0), Vec3::new(0.0, 0.0, 200.0), Vec3::new(0.0, 300.0, 200.0)], p.rows(), |a, b, t| a.lerp(b, t));
        let mut f = Flag { params: p, phases: [0.1, 0.2, 0.3, 0.4], scroll: [0.0; 2] };
        let g0 = f.grid(0.0, &base);
        for _ in 0..30 {
            f.tick(0.0);
        }
        let g1 = f.grid(0.0, &base);
        for j in 0..p.rows() {
            assert!(g0[j * COLUMNS].distance(base[j * COLUMNS]) < 1e-3, "row {j}: the staff side stays");
        }
        assert!(g0[COLUMNS - 1].distance(g1[COLUMNS - 1]) > 1.0, "the free end moves");
        let calm = Flag { params: FlagParams { amplitude: [0.0; 4], calm: Vec3::new(0.0, 0.0, -100.0), ..FlagParams::default() }, phases: [0.0; 4], scroll: [0.0; 2] };
        let g = calm.grid(0.0, &base[..2 * COLUMNS]);
        assert!((g[COLUMNS - 1].z - (base[COLUMNS - 1].z - 100.0)).abs() < 1e-3);
    }
}
