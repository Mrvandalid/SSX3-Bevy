//! The riders' lighting (`docs/code/render.md`, *Light sets*): the light
//! set each rider is drawn with, built as the game builds it.
//!
//! A light set is the ten coefficients of a quadratic in the normal, RGBA
//! ([`LightSet`]). Each tick a rider's effects record eases toward the
//! WorldPainter Lighting setting's sets at the rider ([`ViewLighting`],
//! `fx_view_step` `0x2ED1B8`); each frame `rider_lighting` (`0x1220D8`)
//! starts from that, adds a rim lobe into the alpha turned to face the
//! camera ([`add_rim`]), the eight strongest of the world's lights near the
//! hips ([`add_world_light`]) and the board's lights (a trick boost's light
//! from above). The kind-6 VU1 program scales the set by 255 (pair 554) and
//! evaluates it at each vertex's normal in world axes ([`colour`]).

use glam::Vec3;
use ssx3_formats::irradiance::{Irradiance, LightSet};
use ssx3_formats::world::light::{Light, kind};
use ssx3_formats::world::painter::{self, Painter};

/// `lightset_add_directional`'s constants (`0x4A033C`–`0x4A0364`): the
/// order-2 harmonics' normalisations, then Ramamoorthi and Hanrahan's
/// cosine-lobe weights (2 c₁, 2 c₂, c₄, c₅, c₁, c₃).
const Y00: f32 = 0.282095;
const Y1: f32 = 0.488603;
const Y2: f32 = 1.092548;
const Y20: f32 = 0.315392;
const Y22: f32 = 0.546274;
const C1X2: f32 = 0.858086;
const C2X2: f32 = 1.023328;
const C4: f32 = 0.886227;
const C5: f32 = 0.247708;
const C1: f32 = 0.429043;
const C3: f32 = 0.743125;

/// An empty set (`lightset_clear` `0x388DB0`).
pub fn clear() -> LightSet {
    LightSet([[0.0; 4]; 10])
}

/// `lightset_add_directional` (`0x388E58`, through `0x389070` with a scale
/// of 1): a light from `dir` (unit, toward the light) of RGB `colour` ×
/// `scale`, projected on the order-2 harmonics and convolved with the
/// cosine lobe, added to the RGB channels in the routine's grouping.
pub fn add_directional(set: &mut LightSet, dir: Vec3, colour: [f32; 3], scale: f32) {
    let Vec3 { x, y, z } = dir;
    let x2_y2 = x * x - y * y;
    let z2_1 = z * 3.0 * z - 1.0;
    let q = &mut set.0;
    for c in 0..3 {
        let k = colour[c] * scale;
        let l00 = k * Y00;
        let l1 = k * Y1;
        let (l1x, l1y, l1z) = (l1 * x, l1 * y, l1 * z);
        let l2 = k * Y2;
        let (l2x, l2y) = (l2 * x, l2 * y);
        let (l2xz, l2yz, l2xy) = (l2x * z, l2y * z, l2x * y);
        let l20 = k * Y20 * z2_1;
        let l22 = k * Y22 * x2_y2;
        q[0][c] += l00 * C4 - l20 * C5;
        let l22c = l22 * C1;
        q[1][c] += l22c;
        q[2][c] -= l22c;
        q[3][c] += l20 * C3;
        q[4][c] += l2xy * C1X2;
        q[5][c] += l2xz * C1X2;
        q[6][c] += l2yz * C1X2;
        q[7][c] += l1x * C2X2;
        q[8][c] += l1y * C2X2;
        q[9][c] += l1z * C2X2;
    }
}

/// `lightset_add_ambient` (`0x3890A8`): an RGB onto the constant term.
pub fn add_ambient(set: &mut LightSet, rgb: [f32; 3]) {
    for (c, v) in rgb.iter().enumerate() {
        set.0[0][c] += v;
    }
}

/// `lightset_scale` (`0x389360`): every coefficient × `f`.
pub fn scaled(set: &LightSet, f: f32) -> LightSet {
    LightSet(set.0.map(|q| q.map(|v| v * f)))
}

/// `lightset_add` (`0x389280`): the sum, lane by lane.
pub fn sum(a: &LightSet, b: &LightSet) -> LightSet {
    let mut out = *a;
    for (o, q) in out.0.iter_mut().zip(b.0) {
        for (v, w) in o.iter_mut().zip(q) {
            *v += w;
        }
    }
    out
}

/// `lightset_rotate` (`0x389390`) on the channels `first..=last`: the
/// quadratic re-expressed so that its value at `n` is the old one at `n·m`
/// (`m` row-major, the normal a row vector).
pub fn rotate(set: &mut LightSet, m: [[f32; 3]; 3], first: usize, last: usize) {
    let [[m0, m1, m2], [m3, m4, m5], [m6, m7, m8]] = m;
    for c in first..=last {
        let q = &mut set.0;
        let (a, b, cc, d, e, f) = (q[1][c], q[2][c], q[3][c], q[4][c], q[5][c], q[6][c]);
        let (gx, gy, gz) = (q[7][c], q[8][c], q[9][c]);
        // The routine's shared products.
        let (d3, d6, d0) = (d * m3, d * m6, d * m0);
        let (e0, e6, e3) = (e * m0, e * m6, e * m3);
        let (f7, f4, f1) = (f * m7, f * m4, f * m1);
        let (b2, c2, a2) = (b + b, cc + cc, a + a);
        q[1][c] = b * m1 * m1 + cc * m2 * m2 + d0 * m1 + a * m0 * m0 + f1 * m2 + e0 * m2;
        q[2][c] = f4 * m5 + e3 * m5 + b * m4 * m4 + cc * m5 * m5 + a * m3 * m3 + d3 * m4;
        q[3][c] = cc * m8 * m8 + e6 * m8 + d6 * m7 + b * m7 * m7 + a * m6 * m6 + f7 * m8;
        q[4][c] = d3 * m1 + b2 * m1 * m4 + e0 * m5 + c2 * m2 * m5 + f4 * m2 + f1 * m5 + e3 * m2 + d0 * m4 + a2 * m0 * m3;
        q[5][c] = d6 * m1 + f7 * m2 + d0 * m7 + e0 * m8 + a2 * m0 * m6 + b2 * m1 * m7 + c2 * m2 * m8 + e6 * m2 + f1 * m8;
        q[6][c] = a2 * m3 * m6 + d3 * m7 + e6 * m5 + c2 * m5 * m8 + f7 * m5 + e3 * m8 + f4 * m8 + d6 * m4 + b2 * m4 * m7;
        q[7][c] = gz * m2 + gy * m1 + gx * m0;
        q[8][c] = gx * m3 + gz * m5 + gy * m4;
        q[9][c] = gz * m8 + gy * m7 + gx * m6;
    }
}

/// `lightset_add_alpha_scaled` (`0x389170`): `src`'s alpha channel × `f`
/// onto `target`'s.
pub fn add_alpha_scaled(target: &mut LightSet, src: &LightSet, f: f32) {
    for (t, s) in target.0.iter_mut().zip(src.0) {
        t[3] += s[3] * f;
    }
}

/// The rim lobe `lightset_add_rotated` builds, in the alpha channel only
/// (the other lanes are whatever its stack held; nothing reads them): c₀
/// [gp−0x2708], y² −0 (`0x4A3D58`), z² [gp−0x2704], x [gp−0x2700]; its z
/// axis is turned to the line of sight, so it is brightest across it.
const RIM: [(usize, f32); 4] = [(0, 0.495416), (2, -0.0), (3, -1.48625), (7, 0.20466559)];

/// The scale on the rim's strength ([gp−0x26F0]).
const RIM_SCALE: f32 = 0.75000656;

/// Below this the line of sight counts as vertical ([gp−0x26FC]).
const LEVEL: f32 = 0.001;

/// One sine and cosine turn about a unit axis, as `lightset_add_rotated`
/// builds it (Rodrigues' formula, its products in the routine's order),
/// rows for a row vector.
fn axis_turn(a: Vec3, angle: f32) -> [[f32; 3]; 3] {
    let (s, c) = angle.sin_cos();
    let k = 1.0 - c;
    let (kz, kx, ky) = (k * a.z, k * a.x, k * a.y);
    let (sz, sx, sy) = (s * a.z, s * a.x, s * a.y);
    [
        [kx * a.x + c, ky * a.x - sz, kz * a.x + sy],
        [kx * a.y + sz, ky * a.y + c, kz * a.y - sx],
        [kx * a.z - sy, ky * a.z + sx, kz * a.z + c],
    ]
}

fn mul3(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() {
            *v = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

/// `lightset_add_rotated` (`0x389808`, from `rider_lighting` with the
/// Lighting setting's second value as `scale`): the line of sight from the
/// camera's eye to `at` (the hips) as a yaw (`π/2 − asin` of its level
/// part's x, `2π −` that when y is negative) and a pitch (`atan` of z over
/// the level part); the rim lobe turned by the pitch about Y, the yaw about
/// Z and the axes' swap at `0x500660` ((x, y, z) → (−y, z, x)), so its z is
/// the line of sight; its alpha × `scale` × 0.75000656 added to `target`'s.
pub fn add_rim(target: &mut LightSet, eye: Vec3, at: Vec3, scale: f32) {
    let d = at - eye;
    let n = d * (1.0 / d.length());
    let level = (n.x * n.x + n.y * n.y).sqrt();
    let pitch = (n.z / level).atan();
    let yaw = if 0.0 < level {
        let yaw = if level < LEVEL {
            0.0
        } else {
            let c = n.x / level;
            let c = if -1.0 <= c { c.min(1.0) } else { -1.0 };
            std::f32::consts::FRAC_PI_2 - c.asin()
        };
        if n.y < 0.0 { std::f32::consts::TAU - yaw } else { yaw }
    } else {
        0.0
    };
    let turn = mul3(&axis_turn(Vec3::Y, pitch), &axis_turn(Vec3::Z, -yaw));
    // The local-to-world turn's transpose (world to the lobe's frame), then
    // the axes' swap: rows (0, 0, 1), (−1, 0, 0), (0, 1, 0).
    let t = [[turn[0][0], turn[1][0], turn[2][0]], [turn[0][1], turn[1][1], turn[2][1]], [turn[0][2], turn[1][2], turn[2][2]]];
    let m = mul3(&t, &[[0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    let mut lobe = clear();
    for (k, v) in RIM {
        lobe.0[k][3] = v;
    }
    rotate(&mut lobe, m, 3, 3);
    add_alpha_scaled(target, &lobe, scale * RIM_SCALE);
}

/// A rider's vertex colour (the kind-6 program's pair 115, the set scaled
/// by 255 at pair 554): the quadratic at the normal `n` (world axes), each
/// channel × 255 clamped to 0–255 and truncated, alpha included.
pub fn colour(set: &LightSet, n: Vec3) -> [u8; 4] {
    let terms = [1.0, n.x * n.x, n.y * n.y, n.z * n.z, n.x * n.y, n.z * n.x, n.y * n.z, n.x, n.y, n.z];
    let channel = |c: usize| set.0.iter().zip(terms).fold(0.0f32, |acc, (q, t)| acc + q[c] * 255.0 * t).clamp(0.0, 255.0) as u8;
    [channel(0), channel(1), channel(2), channel(3)]
}

/// `fx_colour_brightness` (`0x2EDC28`) of an (A, R, G, B) colour: its luma
/// (0.299, 0.587, 0.114) as 0 at 0.1, 1 from 0.45, between them
/// ((luma − 0.1) / 0.35)^0.60011756 (through `logf`, `expf`).
pub fn brightness(c: [f32; 4]) -> f32 {
    let luma = c[1] * 0.299 + c[2] * 0.587 + c[3] * 0.114;
    if luma <= 0.1 {
        0.0
    } else if luma < 0.45 {
        let x = (((luma - 0.1) / 0.35).ln() * 0.600_117_56).exp();
        if 0.0 <= x { x.min(1.0) } else { 0.0 }
    } else {
        1.0
    }
}

/// The light sets' default (gp+0x12EC, set by `0x22E170` when an event
/// loads): `BPBR1` for events 1, 11, 18, `CPBR1` for 2, 9, 12, 19, `DPBR1`
/// for 3, 6, 15, 20, `EPBR1` for 4, 7, 10, 13, 16, 21, else `APBR1`.
pub fn default_set_name(event: usize) -> &'static str {
    match event {
        1 | 11 | 18 => "BPBR1",
        2 | 9 | 12 | 19 => "CPBR1",
        3 | 6 | 15 | 20 => "DPBR1",
        4 | 7 | 10 | 13 | 16 | 21 => "EPBR1",
        _ => "APBR1",
    }
}

/// A light-set name to its set (`irradiance_by_name_cached` `0x2EDD38`): an
/// empty name takes the default, any other the set of that name (the
/// first, 0, when none has it; `irradiance_find` `0x38A7A0`), past the end
/// the last (`irradiance_get`).
pub fn named<'a>(irr: &'a Irradiance, name: &str, default: usize) -> Option<&'a LightSet> {
    irr.get(if name.is_empty() { default } else { irr.find(name) })
}

/// `wp_query_at`'s marker for a query never made (−99999).
const FIRST: f32 = -99999.0;

/// The Lighting setting a query keeps (type 11, reset by `0x2BDF20`): four
/// light-set names (the bright, dark, shaded and objects' sets) and two
/// values (the bright set's share, the rim's strength).
#[derive(Debug, Clone, PartialEq)]
pub struct LightingQuery {
    pub names: [String; 4],
    pub values: [f32; 2],
    moved: f32,
    last: (f32, f32),
}

impl Default for LightingQuery {
    fn default() -> Self {
        LightingQuery { names: Default::default(), values: DEFAULT_VALUES, moved: FIRST, last: (0.0, 0.0) }
    }
}

/// The reset's values (`0x2BDF20`): 1.0 and 0.75; the names empty (the
/// eight zero bytes at gp+0x2360).
const DEFAULT_VALUES: [f32; 2] = [1.0, 0.75];

impl LightingQuery {
    /// The next query snaps (`wp_queries_restart`, `0x2C0110`).
    pub fn restart(&mut self) {
        self.moved = FIRST;
    }

    /// `wp_query_at` (`0x2C04A0`) with the record's own rate, as
    /// [`crate::fog::FogQuery::at`]: the distance moved is added (not on the
    /// first query); with a Lighting record under (x, y) the first query
    /// snaps, a rate r ≥ 0 snaps once the query has moved r, else it blends
    /// by r² (`wp_lighting_blend` `0x2BD2D0`: the names copied as they are,
    /// the values eased by the factor squared); values equal to the record's
    /// zero the distance; no record resets it (names empty, values 1.0 and
    /// 0.75, the distance 0); a record of another type leaves it.
    pub fn at(&mut self, painter: Option<&Painter>, x: f32, y: f32) {
        let first = self.moved == FIRST;
        if !first {
            self.moved += ((self.last.0 - x) * (self.last.0 - x) + (self.last.1 - y) * (self.last.1 - y)).sqrt();
        }
        self.last = (x, y);
        let layer = painter.and_then(|p| p.layer(painter::setting::LIGHTING));
        let Some(record) = layer.and_then(|l| l.record(x, y)) else {
            *self = LightingQuery { moved: 0.0, last: self.last, ..Default::default() };
            return;
        };
        if record.kind != painter::setting::LIGHTING as u32 {
            return;
        }
        let Some(l) = painter.and_then(|p| p.lighting_at(x, y)) else { return };
        if self.names == l.names && self.values == l.values {
            self.moved = 0.0;
        }
        let f = if first {
            self.moved = 0.0;
            -1.0
        } else if l.rate >= 0.0 && l.rate <= self.moved {
            self.moved = 0.0;
            1.0
        } else {
            -l.rate
        };
        let f2 = f * f;
        self.names = l.names;
        for (v, t) in self.values.iter_mut().zip(l.values) {
            *v = f2 * t + (1.0 - f2) * *v;
        }
    }
}

/// How far a rider's set moves toward its target each tick (gp+0xA98).
const EASE: f32 = 0.5;

/// The shade's decay and push a tick, and the level above which the
/// shaded set is taken ([gp−0x397C], [gp−0x3978], [gp−0x3968]).
const SHADE_DECAY: f32 = 0.9;
const SHADE_PUSH: f32 = 0.1;
const SHADE_LEVEL: f32 = 0.1;

/// A rider's effects record's lighting (views 0–5 of `0x4F9D70`): its
/// Lighting query (`+0x1C`), the shade (`+0x24`) and the light set
/// (`+0x50`, zero at boot).
#[derive(Debug, Clone)]
pub struct ViewLighting {
    pub query: LightingQuery,
    pub shade: f32,
    pub set: LightSet,
}

impl Default for ViewLighting {
    fn default() -> Self {
        ViewLighting { query: LightingQuery::default(), shade: 0.0, set: clear() }
    }
}

impl ViewLighting {
    /// The query at the start of `fx_view_step` (`0x2ED1B8`), at the
    /// rider's ground point, on the WorldPainter of gp+0x788 (the player's
    /// location, shared by every view), and the shade: × 0.9, + 0.1 while
    /// the rider is in a shade volume (`Rider+0x3FC`, script native 74).
    pub fn query(&mut self, painter: Option<&Painter>, x: f32, y: f32, in_shade: bool) {
        self.query.at(painter, x, y);
        self.shade *= SHADE_DECAY;
        if in_shade {
            self.shade += SHADE_PUSH;
        }
    }

    /// The end of `fx_view_step`, after the ground colour: out of the shade
    /// the first and second named sets blended by the second ground
    /// colour's [`brightness`] × the setting's first value, in shade the
    /// third; the record's set eased halfway toward it.
    pub fn step_set(&mut self, second_colour: [f32; 4], irr: &Irradiance, default: usize) {
        let empty = clear();
        let set = |k: usize| *named(irr, &self.query.names[k], default).unwrap_or(&empty);
        // `lightset_scale` and `lightset_add` (the bright and dark sets
        // weighted, the result halved), or `lightset_scaled_copy` (`0x3892F0`,
        // the shaded set halved); the record's own set halved and added.
        let toward = if self.shade <= SHADE_LEVEL {
            let share = brightness(second_colour) * self.query.values[0];
            scaled(&sum(&scaled(&set(0), share), &scaled(&set(1), 1.0 - share)), EASE)
        } else {
            scaled(&set(2), EASE)
        };
        self.set = sum(&toward, &scaled(&self.set, 1.0 - EASE));
    }
}

/// The range fade's constants, for spots and points alike ([gp−0x26EC]…,
/// [gp−0x26E0]…, and `rtl`'s [gp−0x38B8]…): lights reaching less than
/// 5000 cm don't fade; others fade out from 3750 cm to 5000.
const FADE_REACH: f32 = 5000.0;
const FADE_FROM: f32 = 3750.0;
const FADE_RATE: f32 = 0.0008;

fn range_fade(light: &Light, dist: f32) -> f32 {
    if light.range < FADE_REACH || dist <= FADE_FROM { 1.0 } else { 1.0 - (dist - FADE_FROM) * FADE_RATE }
}

/// The distance falloff in x = 100 / distance (1 at 1 m and nearer).
fn falloff(light: &Light, x: f32) -> f32 {
    if x >= 1.0 {
        return 1.0;
    }
    match light.falloff {
        1 => x,
        2 => x * x,
        3 => x * x * x,
        _ => 1.0,
    }
}

/// `v` to the power `n` as the routines take it: by cases to 4, else by
/// squaring (a negative power through 1/v), 0 at v = 0.
fn power(v: f32, n: i8) -> f32 {
    match n {
        0 => 1.0,
        1 => v,
        2 => v * v,
        3 => v * v * v,
        4 => v * v * v * v,
        _ if v == 0.0 => 0.0,
        _ => {
            let (mut base, mut n) = if n < 0 { (1.0 / v, -i32::from(n)) } else { (v, i32::from(n)) };
            let mut out = 1.0;
            while n != 0 {
                if n & 1 != 0 {
                    out *= base;
                }
                base *= base;
                n >>= 1;
            }
            out
        }
    }
}

/// A light's reach to `p` (`0x38A168`, `0x38A080`, `rtl_light_geometry`
/// `0x2F5E90`): the distance and its inverse (1 and 1 at the light itself),
/// `None` beyond the range.
fn reach(light: &Light, p: Vec3) -> Option<(Vec3, f32, f32)> {
    let d = Vec3::from(light.position) - p;
    let d2 = d.x * d.x + d.y * d.y + d.z * d.z;
    if light.range * light.range < d2 {
        return None;
    }
    if d2 == 0.0 { Some((d, 1.0, 1.0)) } else { Some((d, d2.sqrt(), 1.0 / d2.sqrt())) }
}

/// The cone's share at a cosine (both routines): the inner cone's power of
/// the cosine inside it, toward the outer cone the inner's power × how far
/// between them.
fn cone(light: &Light, cos: f32) -> f32 {
    if light.inner <= cos { power(cos, light.cone_power) } else { power(light.inner, light.cone_power) * ((cos - light.outer) / (light.inner - light.outer)) }
}

/// `rtl_light_strength` (`0x2F5A58`): how strongly a light reaches `p`, for
/// picking: a directional light its weight; a spot or a point its weight ×
/// the falloff × its intensity × the range fade (× the cone for a spot,
/// nothing outside the outer cone); an ambient light none.
pub fn pick_strength(light: &Light, p: Vec3) -> f32 {
    match light.kind {
        kind::DIRECTIONAL => light.priority,
        kind::SPOT => {
            let Some((d, dist, inv)) = reach(light, p) else { return 0.0 };
            let cos = -(d.x * light.direction[0] + d.y * light.direction[1] + d.z * light.direction[2]) * inv;
            if cos < light.outer {
                return 0.0;
            }
            let s = falloff(light, inv * 100.0) * light.intensity * range_fade(light, dist);
            light.priority * (s * cone(light, cos))
        }
        kind::POINT => {
            let Some((_, dist, inv)) = reach(light, p) else { return 0.0 };
            light.priority * (falloff(light, inv * 100.0) * light.intensity * range_fade(light, dist))
        }
        _ => 0.0,
    }
}

/// `rtl_pick_lights` (`0x2F5890`): the `n` lights reaching `p` most
/// strongly ([`pick_strength`] above 0), strongest first, a light as strong
/// as one kept going before it; once `n` are kept a light must beat the
/// weakest.
pub fn pick<'a>(lights: impl IntoIterator<Item = &'a Light>, p: Vec3, n: usize) -> Vec<&'a Light> {
    let mut kept: Vec<(&Light, f32)> = Vec::with_capacity(n);
    for light in lights {
        let s = pick_strength(light, p);
        let floor = if kept.len() == n { kept.last().map_or(0.0, |k| k.1) } else { 0.0 };
        if n == 0 || s <= floor {
            continue;
        }
        let at = kept.iter().position(|k| s >= k.1).unwrap_or(kept.len());
        if at < n {
            kept.insert(at, (light, s));
            kept.truncate(n);
        }
    }
    kept.into_iter().map(|k| k.0).collect()
}

/// The farthest a placed light reaches (cm; gp−0x23C0, 5000.0).
const MOST_RANGE: f32 = 5000.0;

/// Whether the loader places a light in the octree (`0x3AA7A0`): a spot or
/// a point without flag 0x100.
pub fn placed(light: &Light) -> bool {
    light.flags & 0x100 == 0 && (kind::SPOT..=kind::POINT).contains(&light.kind)
}

/// The world's lights as the loader places them in the octree, and the
/// near sets the picking reads them from.
#[derive(Clone, Debug, Default)]
pub struct WorldLights {
    /// Every light block, in load order (those placed with their range held
    /// to 5000 cm).
    pub lights: Vec<Light>,
    /// The placed ones' indices on the octree's third list.
    octree: crate::octree::Octree<usize>,
}

impl WorldLights {
    /// The lights of the loaded blocks, in the order they load: each kind-6
    /// block through the block handler's `+0xAC` (`0x3AA7A0`) and, accepted,
    /// into the octree by its box (`+0x44`–`+0x58`) as an object of type 6
    /// (`chunkresolve_block_loaded` `0x3AA9B8`). A light with flag 0x100 is
    /// refused, and so is every kind but a spot or a point (the directional
    /// and ambient lights never reach a near set); an accepted light's range
    /// is held to 5000 cm.
    pub fn new(lights: impl IntoIterator<Item = Light>) -> Self {
        Self::new_in(&crate::octree::Roots::default(), lights)
    }

    /// [`Self::new`] into the world's one octree, whose roots everything
    /// filed in it has grown (`crate::octree::world_roots`).
    pub fn new_in(roots: &crate::octree::Roots, lights: impl IntoIterator<Item = Light>) -> Self {
        let mut w = WorldLights { octree: crate::octree::Octree::with_roots(roots), ..Default::default() };
        for mut light in lights {
            if placed(&light) {
                if MOST_RANGE < light.range {
                    light.range = MOST_RANGE;
                }
                w.octree.insert(Vec3::from(light.bounds[0]), Vec3::from(light.bounds[1]), w.lights.len());
            }
            w.lights.push(light);
        }
        w
    }

    /// Only the lights `order` names (indices into [`Self::lights`]) in the
    /// octree, in that order (the loaded locations' blocks as they loaded:
    /// each onto the head of its node's list), under `roots`; the others
    /// kept, unplaced, at their indices. A location's unloading takes its
    /// lights out (`worldcache_location_close`), the rest keeping their
    /// order.
    pub fn place(&mut self, roots: &crate::octree::Roots, order: impl IntoIterator<Item = usize>) {
        self.octree = crate::octree::Octree::with_roots(roots);
        for i in order {
            if let Some(light) = self.lights.get(i).filter(|l| placed(l)) {
                self.octree.insert(Vec3::from(light.bounds[0]), Vec3::from(light.bounds[1]), i);
            }
        }
    }

    /// The lights on the near set's third list for the box `lo`–`hi`
    /// (`0x330F18`, `world_collect_near` `0x332880`; [`crate::octree`]), by
    /// index, in the walk's order.
    pub fn near(&self, lo: Vec3, hi: Vec3) -> Vec<usize> {
        self.octree.near(lo, hi).into_iter().copied().collect()
    }

    /// [`pick`] of `n` at `p` from the lights `near` names.
    pub fn pick(&self, near: &[usize], p: Vec3, n: usize) -> Vec<usize> {
        let picked = pick(near.iter().filter_map(|&i| self.lights.get(i)), p, n);
        picked.iter().filter_map(|l| self.lights.iter().position(|m| std::ptr::eq(m, *l))).collect()
    }
}

/// The strongest a world light adds (`0x38A1F8`'s clamp).
const MOST: f32 = 5.0;

/// `lightset_add_world_light` (`0x38A1F8`): a spot or a point light as a
/// directional light from its direction at `p`, of its colour × the
/// falloff × its intensity × the range fade (× the cone for a spot, nothing
/// outside the outer cone), held to 0–5; other kinds add nothing.
pub fn add_world_light(set: &mut LightSet, p: Vec3, light: &Light) {
    let (dir, s) = match light.kind {
        kind::SPOT => {
            let Some((d, dist, inv)) = reach(light, p) else { return };
            let cos = -(d.x * inv * light.direction[0] + d.y * inv * light.direction[1] + d.z * inv * light.direction[2]);
            if cos < light.outer {
                return;
            }
            let s = falloff(light, inv * 100.0) * light.intensity * range_fade(light, dist);
            (d * inv, s * cone(light, cos))
        }
        kind::POINT => {
            let Some((d, dist, inv)) = reach(light, p) else { return };
            (d * inv, falloff(light, inv * 100.0) * light.intensity * range_fade(light, dist))
        }
        _ => return,
    };
    let s = if 0.0 <= s { s.min(MOST) } else { 0.0 };
    add_directional(set, dir, light.colour.map(|c| c * s), 1.0);
}

/// The trick boost's light on the board (`fx_trick_glow_step` `0x2EAAF8`:
/// `machine_lights_add` with (2, 2, 2) from straight up while
/// `Rider+0x2EC` runs).
const BOOST_COLOUR: [f32; 3] = [2.0, 2.0, 2.0];

/// `rider_bounds` (`0x11E150`): the rider's box (`Rider+0x400`, `+0x410`),
/// the root `at` (`+0x110`) and the eight corners ±150 cm along its forward
/// (`+0x1B0`), ±100 across (`+0x1A0`), +250 and −50 along its up (`+0x1C0`),
/// each summed in that order. The near set its lights are picked from is
/// gathered in it ([`WorldLights::near`]).
pub fn rider_box(at: Vec3, across: Vec3, forward: Vec3, up: Vec3) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (at, at);
    for f in [150.0, -150.0] {
        for s in [100.0, -100.0] {
            for u in [250.0, -50.0] {
                let corner = at + forward * f + across * s + up * u;
                lo = lo.min(corner);
                hi = hi.max(corner);
            }
        }
    }
    (lo, hi)
}

/// `rider_lighting` (`0x1220D8`): the rider's effects record's set, the rim
/// at the hips seen from `eye` × the Lighting setting's second value, each
/// picked light at the hips, then the board's lights (no ambient in this
/// build; a trick boost's light).
pub fn rider_set(view: &ViewLighting, eye: Vec3, hips: Vec3, lights: &[&Light], trick_boost: bool) -> LightSet {
    let mut set = view.set;
    add_rim(&mut set, eye, hips, view.query.values[1]);
    for light in lights {
        add_world_light(&mut set, hips, light);
    }
    if trick_boost {
        add_directional(&mut set, Vec3::Z, BOOST_COLOUR, 1.0);
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(set: &LightSet, n: Vec3, c: usize) -> f32 {
        let t = [1.0, n.x * n.x, n.y * n.y, n.z * n.z, n.x * n.y, n.z * n.x, n.y * n.z, n.x, n.y, n.z];
        set.0.iter().zip(t).map(|(q, t)| q[c] * t).sum()
    }

    #[test]
    fn a_light_from_above_lights_the_tops() {
        let mut s = clear();
        add_directional(&mut s, Vec3::Z, [1.0, 0.5, 0.0], 1.0);
        // The cosine lobe's order-2 fit: 1.0625 facing it, 0.0625 away, 0.09375 across.
        assert!((eval(&s, Vec3::Z, 0) - 1.0625).abs() < 1e-4);
        assert!((eval(&s, -Vec3::Z, 0) - 0.0625).abs() < 1e-4);
        assert!((eval(&s, Vec3::X, 0) - 0.09375).abs() < 1e-4);
        assert!((eval(&s, Vec3::Z, 1) - 0.53125).abs() < 1e-4);
        assert_eq!(s.0[9][3], 0.0);
        // Turned to come from +x, the same lobe about x.
        let mut t = clear();
        add_directional(&mut t, Vec3::X, [1.0, 0.0, 0.0], 1.0);
        assert!((eval(&t, Vec3::X, 0) - 1.0625).abs() < 1e-4);
        assert!((eval(&t, Vec3::Y, 0) - 0.09375).abs() < 1e-4);
    }

    #[test]
    fn a_rotation_moves_the_lobe() {
        let mut s = clear();
        add_directional(&mut s, Vec3::Z, [1.0; 3], 1.0);
        let before = eval(&s, Vec3::Z, 0);
        // n·m with m taking x to z: the lobe now faces x.
        rotate(&mut s, [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]], 0, 2);
        assert!((eval(&s, Vec3::X, 0) - before).abs() < 1e-5);
        assert!((eval(&s, Vec3::new(0.6, 0.0, 0.8), 0) - eval(&{
            let mut r = clear();
            add_directional(&mut r, Vec3::Z, [1.0; 3], 1.0);
            r
        }, Vec3::new(-0.8, 0.0, 0.6), 0)).abs() < 1e-5);
    }

    #[test]
    fn the_rim_is_brightest_across_the_line_of_sight() {
        let mut s = clear();
        add_rim(&mut s, Vec3::ZERO, Vec3::new(500.0, 0.0, 0.0), 1.0);
        let a = |n: Vec3| eval(&s, n, 3) / RIM_SCALE;
        // Facing the camera or away: below zero (clamped to none).
        assert!(a(-Vec3::X) < -0.9 && a(Vec3::X) < -0.9);
        // Across: 0.495 and the x term on the sides, (n·m) = (−y, z, x).
        assert!((a(Vec3::Z) - 0.495416).abs() < 1e-5);
        assert!((a(-Vec3::Y) - (0.495416 + 0.20466559)).abs() < 1e-5);
        assert!((a(Vec3::Y) - (0.495416 - 0.20466559)).abs() < 1e-5);
        assert_eq!(s.0[0][0], 0.0);
        // Seen from the side the lobe turns with the line of sight.
        let mut t = clear();
        add_rim(&mut t, Vec3::ZERO, Vec3::new(0.0, 500.0, 0.0), 1.0);
        assert!(eval(&t, -Vec3::Y, 3) < -0.5 && eval(&t, Vec3::X, 3) > 0.2);
    }

    #[test]
    fn brightness_curve() {
        assert_eq!(brightness([0.5, 0.1, 0.1, 0.1]), 0.0);
        assert_eq!(brightness([0.5, 0.6, 0.6, 0.6]), 1.0);
        let mid = brightness([0.5, 0.275, 0.275, 0.275]);
        assert!((mid - 0.5f32.powf(0.600_117_56)).abs() < 1e-4, "{mid}");
    }

    fn point(at: [f32; 3], intensity: f32, range: f32, falloff: i8) -> Light {
        Light { flags: 0, kind: kind::POINT, intensity, priority: 0.5, range, colour: [1.0, 0.5, 0.25], direction: [1.0, 0.0, 0.0], position: at, bounds: [[0.0; 3]; 2], inner: 0.0, outer: 0.0, falloff, cone_power: 0 }
    }

    #[test]
    fn point_lights_fall_off_and_are_picked_strongest_first() {
        let near = point([200.0, 0.0, 0.0], 100.0, 3000.0, 2);
        let far = point([1000.0, 0.0, 0.0], 100.0, 3000.0, 2);
        let out = point([4000.0, 0.0, 0.0], 100.0, 3000.0, 2);
        assert!((pick_strength(&near, Vec3::ZERO) - 0.5 * 0.25 * 100.0).abs() < 1e-3);
        assert!((pick_strength(&far, Vec3::ZERO) - 0.5 * 0.01 * 100.0).abs() < 1e-3);
        assert_eq!(pick_strength(&out, Vec3::ZERO), 0.0);
        let picked = pick([&far, &out, &near], Vec3::ZERO, 8);
        assert_eq!(picked.len(), 2);
        assert!(std::ptr::eq(picked[0], &near) && std::ptr::eq(picked[1], &far));
        assert_eq!(pick([&far, &near], Vec3::ZERO, 1).len(), 1);
        // Added: 0.25 × 100 = 25, held to 5, from +x.
        let mut s = clear();
        add_world_light(&mut s, Vec3::ZERO, &near);
        let mut e = clear();
        add_directional(&mut e, Vec3::X, [5.0, 2.5, 1.25], 1.0);
        assert_eq!(s, e);
    }

    #[test]
    fn spots_light_only_their_cone() {
        let mut spot = point([0.0, 0.0, 300.0], 50.0, 3000.0, 2);
        spot.kind = kind::SPOT;
        spot.direction = [0.0, 0.0, -1.0];
        (spot.inner, spot.outer, spot.cone_power) = (0.9, 0.8, 0);
        assert!(pick_strength(&spot, Vec3::ZERO) > 0.0);
        assert_eq!(pick_strength(&spot, Vec3::new(1000.0, 0.0, 0.0)), 0.0);
        // Halfway between the cones: half the strength.
        let p = Vec3::new(300.0 * (1.0f32 - 0.85 * 0.85).sqrt() / 0.85, 0.0, 0.0);
        let full = pick_strength(&point([0.0, 0.0, 300.0], 50.0, 3000.0, 2), p);
        assert!((pick_strength(&spot, p) - full * 0.5).abs() < full * 1e-3);
    }

    #[test]
    fn the_view_set_eases_toward_the_bright_and_dark_sets() {
        let mut irr = Irradiance { names: vec!["APBR1".into(), "APDK1".into(), "APTN1".into()], sets: vec![] };
        for v in [1.0, 0.0, 0.25] {
            irr.sets.push(LightSet([[v; 4]; 10]));
        }
        let mut v = ViewLighting::default();
        v.query.names = ["APBR1".into(), "APDK1".into(), "APTN1".into(), String::new()];
        v.query.values = [0.5, 0.75];
        // Bright ground: the share is the setting's 0.5; halfway there.
        v.step_set([0.5, 0.6, 0.6, 0.6], &irr, 0);
        assert!((v.set.0[0][0] - 0.25).abs() < 1e-6);
        v.step_set([0.5, 0.6, 0.6, 0.6], &irr, 0);
        assert!((v.set.0[0][0] - 0.375).abs() < 1e-6);
        // In shade the third set.
        v.shade = 0.5;
        v.step_set([0.5, 0.6, 0.6, 0.6], &irr, 0);
        assert!((v.set.0[0][0] - (0.125 + 0.1875)).abs() < 1e-6);
        assert_eq!(default_set_name(0), "APBR1");
        assert_eq!(default_set_name(19), "CPBR1");
    }
}
