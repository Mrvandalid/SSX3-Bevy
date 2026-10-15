//! The falling snow (`SnowFall`, `docs/code/effects.md`, *Snowfall*): six
//! boxes of flakes around the camera, moved by the wind and their fall, the
//! flakes laid out in each box afresh every frame by the kind-5 VU1 program.
//!
//! Each tick the camera's effects record (view 6, `+0x20`) asks the
//! WorldPainter's weather layer at the eye ([`WeatherQuery::at`]);
//! `snowfall_tick` (`0x2E5AC8`) takes sixteen of its values ([`block`]) and
//! steps each box ([`SnowBox::update`]): its count, colour and size from the
//! weather, a gust now and then, the fall, the wrap into the box. The draw
//! (`snowfall_draw` `0x2E5D30`) moves each box against the camera's movement
//! ([`SnowBox::follow`]) and hands it to the renderer (`0x2E5300` →
//! `0x380E50`/`0x381230`), whose VU routine (pair 0 for the first kind,
//! 129 for the second) walks three random sequences seeded by the box, one
//! per axis, wrapping each flake into a box-sized cube centred 0.6 of a box
//! ahead of the eye ([`SnowBox::flakes`]): `sfal` sprites facing the
//! screen, alpha-blended.

use glam::Vec3;
use ssx3_formats::world::painter::{self, Painter};

use crate::fog::{FIRST, query_values};
use crate::sparkle::{rinit, rnext, vadd, vmul};
use crate::trail::FxRand;

/// The weather setting's values (type 12, `wp_weather_new` `0x2BC820`,
/// vtable `0x4839C8`), and its reset's (`0x2BDF80`): the same.
pub const WEATHER: [f32; 19] = [0.0, 6.0, 0.0, 0.0, 0.0, 10.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.06, 1.0, 1.0, 1.0];

/// The weather setting a query keeps: nineteen values, current ones (each
/// at `+0x08 + 8k`, its target after it; the getters `0x2C1308`… give the
/// current).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherQuery {
    pub values: [f32; 19],
    moved: f32,
    last: (f32, f32),
}

impl Default for WeatherQuery {
    fn default() -> Self {
        WeatherQuery { values: WEATHER, moved: FIRST, last: (0.0, 0.0) }
    }
}

impl WeatherQuery {
    /// The next query snaps (`wp_queries_restart`, `0x2C0110`).
    pub fn restart(&mut self) {
        self.moved = FIRST;
    }

    /// `wp_query_at` (`0x2C04A0`) with the record's own rate, on the
    /// location's WorldPainter: the blend (`wp_weather_blend` `0x2BD3C0`) as
    /// the fog's over all nineteen, equal when all nineteen are
    /// (`0x2BDC08`); no block, layer or record resets them to [`WEATHER`]
    /// and the distance to 0 (`0x2BDF80`).
    pub fn at(&mut self, painter: Option<&Painter>, x: f32, y: f32) -> [f32; 19] {
        if !query_values(&mut self.values, &mut self.moved, &mut self.last, painter, painter::setting::WEATHER, x, y) {
            self.values = WEATHER;
            self.moved = 0.0;
        }
        self.values
    }
}

/// `snowfall_tick`'s sixteen values (b0 … b15) from the camera's record
/// (the getters `0x2EE170`…): weather 0 (× (1 − the record's shade fade);
/// 0 while gp+0xA88), 2 (× (1 − the fade)), 8 (0 while gp+0xA88), 9, 1, 3,
/// 6, 7, 11–18. The cameras' records keep their fade at 0
/// (`fx_views_init`; `fx_view_step` returns before it for them); gp+0xA88
/// (`cued`) is set while a cinematic's cue list holds an interval
/// (`0x280610`, `ssx3_ride::nis`), and then both flake counts are 0.
pub fn block(w: &[f32; 19], cued: bool) -> [f32; 16] {
    let off = |v: f32| if cued { 0.0 } else { v };
    [off(w[0]), w[2], off(w[8]), w[9], w[1], w[3], w[6], w[7], w[11], w[12], w[13], w[14], w[15], w[16], w[17], w[18]]
}

/// The game's tick (`[gp+0x2AF4]+0x10`, 60 a second).
const TICK: f32 = 1.0 / 60.0;

/// The 640-entry sine table (`sine_table_fill` `0x392940`, at `0x5049B8`):
/// the game's sin of k × 2π/512 (k as a float times `[gp−0x269C]`), in
/// the EE's arithmetic.
fn sine(k: usize) -> f32 {
    crate::ee::sin(crate::ee::mul(k as f32, 0.012_271_846))
}

/// A box's wrap of an offset into ±size/2 (`snowbox_update`, `0x2E5158`):
/// past a half, the fraction of a size it reaches, less (or plus) a size.
fn wrap(v: f32, size: f32) -> f32 {
    if size * 0.5 < v {
        (v / size - (v / size) as i32 as f32) * size - size
    } else if v < -(size * 0.5) {
        (v / size - (v / size) as i32 as f32) * size + size
    } else {
        v
    }
}

/// A box of falling snow (`SnowBox`, 0xC0 bytes, `snowbox_init` `0x2E4AB0`).
#[derive(Debug, Clone, PartialEq)]
pub struct SnowBox {
    /// `+0x00`: the view whose camera it follows and whose weather it takes.
    pub view: u8,
    /// `+0x04`: 0 the small flakes, 1 the large faint ones.
    pub kind: u8,
    /// `+0x08`: how many flakes the VU walks.
    pub count: i32,
    /// `+0x0C`: the box's side (cm).
    pub size: f32,
    /// `+0x10`: the gusts' strength (cm/s).
    gust: f32,
    /// `+0x14`: half a flake's side (cm).
    pub half: f32,
    /// `+0x18`: the flakes' alpha (1.0 the GS's 128).
    pub alpha: f32,
    /// `+0x1C`: the fall (cm/s, along Z).
    fall: f32,
    /// `+0x20`: where the flakes' layout sits (cm, within ±size/2).
    pub offset: Vec3,
    /// `+0x30`, `+0x40`: the gust's velocity and the one before it.
    target: Vec3,
    previous: Vec3,
    /// `+0x90`, `+0x94`: the gust's time left and length (s).
    timer: f32,
    length: f32,
    /// `+0x98`–`+0xA0`: the VU's seeds, one per axis (`rand_clock` at set-up).
    pub seeds: [u32; 3],
    /// `+0xA4`–`+0xAC`: the flakes' colour (1.0 the GS's 128).
    pub colour: [f32; 3],
    /// `+0xB0`: the first gust starts from itself.
    first: bool,
}

impl SnowBox {
    /// `snowbox_init(size, half, alpha, fall, …, kind)`: no flakes yet, white,
    /// still, at the box's centre; the identity scaled by the size (`+0x50`,
    /// the box's matrix, which the draw takes as the box's scale).
    pub fn new(size: f32, half: f32, alpha: f32, fall: f32, kind: u8, seeds: [u32; 3]) -> Self {
        SnowBox {
            view: 0,
            kind,
            count: 0,
            size,
            gust: 0.0,
            half,
            alpha,
            fall,
            offset: Vec3::ZERO,
            target: Vec3::ZERO,
            previous: Vec3::ZERO,
            timer: 0.0,
            length: 0.0,
            seeds,
            colour: [1.0; 3],
            first: true,
        }
    }

    /// `snowbox_update` (`0x2E4C78`), a tick: kind 0 takes b8 for its alpha,
    /// b9–b11 its colour, b0 × 500 flakes, gusts of b1 × 500 and b4 for its
    /// half-size; kind 1 b12, b13–b15, b2 × 6 flakes and gusts of b3 × 250.
    /// When a gust ends the next is drawn from the effects' generator: the
    /// wind's direction b5 (degrees, through the sine table) at the
    /// strength, mixed by the turbulence b6 with a random vector within ±
    /// the strength (z random only), lasting 1–5 s. The velocity eases from
    /// the last gust's to the new over it; the box moves by it and by its
    /// fall × b7 along Z, and wraps.
    pub fn update(&mut self, b: &[f32; 16], rand: &mut FxRand) {
        match self.kind {
            0 => {
                self.alpha = b[8];
                self.colour = [b[9], b[10], b[11]];
                self.count = (b[0] * 500.0) as i32;
                self.gust = b[1] * 500.0;
                self.half = b[4];
            }
            1 => {
                self.alpha = b[12];
                self.colour = [b[13], b[14], b[15]];
                self.count = (b[2] * 6.0) as i32;
                self.gust = b[3] * 250.0;
            }
            _ => {}
        }
        self.timer -= TICK;
        if self.timer < 0.0 {
            self.previous = self.target;
            let a = self.gust;
            let r1 = FxRand::step(rand.0);
            let r2 = FxRand::step(r1);
            let r3 = FxRand::step(r2);
            rand.0 = FxRand::step(r3);
            let r = |bits: u32| f32::from_bits(bits) - 1.0;
            let t = b[6];
            let random = |bits: u32| t * (-a + (a - -a) * r(bits));
            let i = ((b[5] * 0.017_453_294 * 81.487_33) as i32 & 0x1FF) as usize;
            self.target = Vec3::new(a * sine(i + 0x80) * (1.0 - t) + random(r1), a * sine(i) * (1.0 - t) + random(r2), random(r3));
            self.length = r(rand.0) * 4.0 + 1.0;
            self.timer = self.length;
            if self.first {
                self.previous = self.target;
                self.first = false;
            }
        }
        let f = self.timer / self.length;
        let velocity = self.target * (1.0 - f) + self.previous * f;
        self.offset += velocity * TICK;
        self.offset += Vec3::Z * (self.fall * b[7] * TICK);
        self.wrap();
    }

    /// The draw's follow (`0x2E5158`): the layout moved back by the camera's
    /// movement since the last frame, so the flakes keep their place in the
    /// world, and wrapped.
    pub fn follow(&mut self, moved: Vec3) {
        self.offset -= moved;
        self.wrap();
    }

    fn wrap(&mut self) {
        self.offset = Vec3::new(wrap(self.offset.x, self.size), wrap(self.offset.y, self.size), wrap(self.offset.z, self.size));
    }

    /// The flakes the VU routine draws this frame (`0x2E5300`, then pair 0
    /// or 129 of the kind-5 program), for a camera looking along `forward`
    /// (unit, the view matrix's forward column, the camera's `+0x80`).
    ///
    /// The cube they fill, in sizes from the eye: [p, p + 1) on each axis,
    /// p = forward × 0.6 − 0.5. The layout's start: the offset in sizes,
    /// moved by one into [p − 0.5, p + 1.5], less 1.5. Each flake: the next
    /// of each axis's random sequence (the VU's `RNEXT`, in [1, 2); the
    /// sequences seeded by the box, so the same flakes every frame) plus the
    /// start, moved by one into [p, p + 1), times the size.
    pub fn flakes(&self, view: &View, out: &mut Vec<Flake>) {
        if self.count <= 0 {
            return;
        }
        let q = 1.0 / self.size;
        let p = view.forward * 0.6 - Vec3::splat(0.5);
        let mut start = self.offset * q;
        for a in 0..3 {
            if start[a] < p[a] - 0.5 {
                start[a] += 1.0;
            }
            if (p[a] + 1.0) + 0.5 < start[a] {
                start[a] -= 1.0;
            }
        }
        let start = start - Vec3::splat(1.5);
        let top = p + Vec3::ONE;
        let byte = |v: f32| (v as i32) as u8;
        let rgb = self.colour.map(|c| byte(c * 128.0));
        let alpha = self.alpha * 128.0;
        // The sequences: each seeded, then one step before the walk.
        let mut r = self.seeds.map(|s| {
            let mut r = rinit(f32::from_bits(s));
            rnext(&mut r);
            r
        });
        for _ in 0..self.count {
            // The VU's sums and products, rounded toward zero.
            let next = [rnext(&mut r[0]), rnext(&mut r[1]), rnext(&mut r[2])];
            let mut u = Vec3::ZERO;
            let mut left = Vec3::ZERO;
            for a in 0..3 {
                u[a] = vadd(next[a], start[a]);
                if vadd(u[a], -p[a]) < 0.0 {
                    u[a] = vadd(u[a], 1.0);
                }
                left[a] = vadd(u[a], -top[a]);
                if left[a] >= 0.0 {
                    u[a] = vadd(u[a], -1.0);
                }
            }
            let pos = Vec3::new(vmul(u.x, self.size), vmul(u.y, self.size), vmul(u.z, self.size));
            let (a, clipped) = if self.kind == 0 {
                (byte(alpha), true)
            } else {
                // Kind 1 fades by its depth in boxes (its clip z × 1/size):
                // in over the first 0.3 where that is at most the flake's
                // left-over from the wrap (the routine meant 0.3, but the
                // wrap's sums overwrite the register), out past 0.8; no
                // clip test.
                let d = view.clip_z(pos.dot(view.forward)) * q;
                let f = if left.z - d >= 0.0 {
                    (d * 3.33).clamp(0.0, 1.0)
                } else if 0.8 - d < 0.0 {
                    (1.0 - (d - 0.8) * 3.33).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                (byte(alpha * f), false)
            };
            out.push(Flake { pos, half: self.half, rgba: [rgb[0], rgb[1], rgb[2], a], clipped });
        }
    }
}

/// What the routine reads of the view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The camera's forward axis (unit, world axes).
    pub forward: Vec3,
    /// The camera's near and far planes (cm).
    pub near: f32,
    pub far: f32,
}

impl View {
    /// The clip matrix's z at view depth `d` (`render_set_projection`
    /// `0x376798`, `gfx+0x5860`: d (f + n)/(f − n) − 2fn/(f − n)).
    pub fn clip_z(&self, d: f32) -> f32 {
        let (n, f) = (self.near, self.far);
        d * ((f + n) / (f - n)) + -(2.0 * f * n) / (f - n)
    }
}

/// The view's screen transform as the snow's routine applies it (VU 0 its
/// scale, VU 1 its offset, from `0x364798`'s kind 5): half the view's width
/// and height in the 512 × 512 frame (y down: the scale's y negative) and
/// its centre in the GS's coordinates (the frame's pixel 0 at 2048 − 256),
/// for view `index` of `views` side by side, its rows from `top` for
/// `height` of the frame (the screen window's shares, `0x3765B0`).
///
/// Each corner is then centre × Q × scale + offset ± (the clip matrix's x
/// and y scales × the half-size × scale) × Q, with Q = 1 / w, and goes to
/// the GS through `FTOI4` (12.4 fixed point, saturating) of which the XYZ2
/// register keeps the low 16 bits: a corner past 4096 pixels wraps, and a
/// flake behind the eye (w < 0) comes out mirrored (`fx/snow.wgsl`).
pub fn screen_transform(views: usize, index: usize, top: f32, height: f32) -> [f32; 4] {
    let width = 512.0 / views.max(1) as f32;
    let (hw, hh) = (width * 0.5, 512.0 * height * 0.5);
    [hw, -hh, 1792.0 + width * index as f32 + hw, 1792.0 + 512.0 * top + hh]
}

/// A flake as the GS gets it: a sprite facing the screen, `sfal` (texture 8,
/// (0, 0) at its corner right and up, (1, 1) left and down), MODULATEd by
/// its colour, blended (Cs − Cd) × As + Cd, depth-tested GREATER without
/// writing it, on layer 7 (after the depth fog, before the light glow and
/// the screen tint).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flake {
    /// Its centre, cm from the eye along the world's axes.
    pub pos: Vec3,
    /// Half its side (cm, at its depth: the projection's x and y scales ×
    /// this / the depth).
    pub half: f32,
    /// R, G, B, A: the GS's bytes, 128 for 1.0 (the low byte of the VU's
    /// integer, as the GS's packed RGBAQ takes it).
    pub rgba: [u8; 4],
    /// Drawn only with its centre inside the clip volume (kind 0's `CLIPw`).
    pub clipped: bool,
}

/// `SnowFall` (`snowfall_new` `0x2E5648`): view 0's six boxes, and with
/// more than one player (the game manager's `+0x7C`) view 1's six after
/// them, their seeds drawn after view 0's. Kind 0: sides 1500, 1500, 2000
/// and 3000 cm, half-size 3, alpha 1, a fall of 200 cm/s; kind 1: two of
/// 2000, half-size 600 (kept: the weather doesn't set it), alpha 0.06, a
/// fall of 100.
#[derive(Debug, Clone, PartialEq)]
pub struct Snowfall {
    pub boxes: Vec<SnowBox>,
    /// Each view's eye at its last draw (`+0x40` + 0x10·view, cm; the
    /// origin at first).
    pub last_eye: [Vec3; 2],
    /// Each view's sixteen values as last taken (`snowfall_tick`'s stack
    /// block, [`Snowfall::tick`]).
    held: [Option<[f32; 16]>; 2],
}

impl Snowfall {
    /// `seeds` stands for `rand_clock`: three draws a box, in order.
    pub fn new(players: usize, mut seeds: impl FnMut() -> u32) -> Self {
        let mut boxes = Vec::new();
        for view in 0..if players > 1 { 2 } else { 1 } {
            let mut make = |size: f32, half: f32, alpha: f32, fall: f32, kind: u8| SnowBox { view, ..SnowBox::new(size, half, alpha, fall, kind, [seeds(), seeds(), seeds()]) };
            boxes.extend([
                make(1500.0, 3.0, 1.0, -200.0, 0),
                make(1500.0, 3.0, 1.0, -200.0, 0),
                make(2000.0, 3.0, 1.0, -200.0, 0),
                make(3000.0, 3.0, 1.0, -200.0, 0),
                make(2000.0, 600.0, 0.06, -100.0, 1),
                make(2000.0, 600.0, 0.06, -100.0, 1),
            ]);
        }
        Snowfall { boxes, last_eye: [Vec3::ZERO; 2], held: [None; 2] }
    }

    /// `snowfall_tick` (`0x2E5AC8`): for each view drawn its camera's
    /// weather (`weather[v]`, records 6 and 7; gp+0xA88 `cued`, [`block`]),
    /// then every box, in order, with its view's values. A box of a view not
    /// drawn (view 1 outside the split) reads a block of the stack the loop
    /// didn't fill; the port gives it its view's values as last taken (view
    /// 0's before any), which changes only its gusts' velocities, not the
    /// generator's draws.
    pub fn tick(&mut self, weather: &[Option<[f32; 19]>; 2], views: usize, cued: bool, rand: &mut FxRand) {
        for (held, w) in self.held.iter_mut().zip(weather).take(views.min(2)) {
            if let Some(w) = w {
                *held = Some(block(w, cued));
            }
        }
        let first = self.held[0].unwrap_or_else(|| block(&WEATHER, cued));
        let blocks = [first, self.held[1].unwrap_or(first)];
        for bx in &mut self.boxes {
            bx.update(&blocks[usize::from(bx.view.min(1))], rand);
        }
    }

    /// `snowfall_draw` (`0x2E5D30`) for view `view`: its boxes follow its
    /// camera's movement since its last draw (`eye`, cm), then lay out their
    /// flakes, in the boxes' order.
    pub fn draw(&mut self, view_index: usize, eye: Vec3, view: &View) -> Vec<Flake> {
        let slot = view_index.min(1);
        let moved = eye - self.last_eye[slot];
        self.last_eye[slot] = eye;
        let mut out = Vec::new();
        for bx in self.boxes.iter_mut().filter(|b| usize::from(b.view) == slot) {
            bx.follow(moved);
            bx.flakes(view, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cue_lists_interval_stops_the_flakes() {
        let mut w = [0.5; 19];
        w[8] = 0.25;
        let b = block(&w, true);
        assert_eq!((b[0], b[2], b[1], b[3]), (0.0, 0.0, 0.5, 0.5));
        assert_eq!(block(&w, false)[2], 0.25);
    }

    fn seeds() -> impl FnMut() -> u32 {
        let mut s = 0x1234_5678u32;
        move || {
            s = s.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            s
        }
    }

    fn weather(snow: f32, haze: f32) -> [f32; 19] {
        let mut w = WEATHER;
        (w[0], w[8], w[11], w[15]) = (snow, haze, 0.9, 0.5);
        w
    }

    const VIEW: View = View { forward: Vec3::X, near: 30.0, far: 30000.0 };

    #[test]
    fn the_screen_transform_centres_one_view_at_2048() {
        assert_eq!(screen_transform(1, 0, 0.0, 1.0), [256.0, -256.0, 2048.0, 2048.0]);
        // The letterbox's band keeps the centre.
        assert_eq!(screen_transform(1, 0, 0.125, 0.75), [256.0, -192.0, 2048.0, 2048.0]);
        assert_eq!(screen_transform(2, 1, 0.0, 1.0), [128.0, -256.0, 2176.0, 2048.0]);
    }

    #[test]
    fn no_record_resets_the_weather() {
        let mut q = WeatherQuery { values: [0.5; 19], ..WeatherQuery::default() };
        assert_eq!(q.at(None, 0.0, 0.0), WEATHER);
        let b = block(&WEATHER, false);
        assert_eq!((b[0], b[4], b[8], b[12]), (0.0, 6.0, 1.0, 0.06));
    }

    #[test]
    fn the_weather_sets_counts_colours_and_sizes() {
        let mut fall = Snowfall::new(1, seeds());
        let mut rand = FxRand::default();
        fall.tick(&[Some(weather(0.2, 1.0)), None], 1, false, &mut rand);
        let small = &fall.boxes[0];
        assert_eq!((small.count, small.half, small.alpha, small.colour), (100, 6.0, 0.9, [1.0; 3]));
        let haze = &fall.boxes[4];
        assert_eq!((haze.count, haze.half, haze.alpha), (6, 600.0, 0.5));
    }

    #[test]
    fn two_players_have_a_set_of_boxes_each() {
        let mut fall = Snowfall::new(2, seeds());
        assert_eq!(fall.boxes.len(), 12);
        assert!(fall.boxes[..6].iter().all(|b| b.view == 0) && fall.boxes[6..].iter().all(|b| b.view == 1));
        // The second set's seeds follow the first's.
        assert_eq!(fall.boxes[6].seeds, {
            let mut s = seeds();
            for _ in 0..18 {
                s();
            }
            [s(), s(), s()]
        });
        let mut rand = FxRand::default();
        // One view drawn: view 1's boxes take view 0's values until a block
        // of their own is taken.
        fall.tick(&[Some(weather(0.2, 1.0)), Some(weather(0.4, 1.0))], 1, false, &mut rand);
        assert_eq!((fall.boxes[0].count, fall.boxes[6].count), (100, 100));
        fall.tick(&[Some(weather(0.2, 1.0)), Some(weather(0.4, 1.0))], 2, false, &mut rand);
        assert_eq!((fall.boxes[0].count, fall.boxes[6].count), (100, 200));
        fall.tick(&[Some(weather(0.0, 1.0)), None], 1, false, &mut rand);
        assert_eq!((fall.boxes[0].count, fall.boxes[6].count), (0, 200));
        // Each view draws its own boxes and keeps its own eye.
        fall.draw(1, Vec3::new(100.0, 0.0, 0.0), &VIEW);
        assert_eq!(fall.last_eye, [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0)]);
    }

    #[test]
    fn still_air_lets_the_snow_fall_and_wrap() {
        let mut fall = Snowfall::new(1, seeds());
        let mut rand = FxRand::default();
        let w = weather(0.2, 0.0);
        for _ in 0..60 {
            fall.tick(&[Some(w), None], 1, false, &mut rand);
        }
        // A second at 200 cm/s (gusts of strength 0); the haze at 100.
        assert!((fall.boxes[0].offset.z + 200.0).abs() < 0.1, "{}", fall.boxes[0].offset);
        assert!((fall.boxes[4].offset.z + 100.0).abs() < 0.1);
        for _ in 0..600 {
            fall.tick(&[Some(w), None], 1, false, &mut rand);
        }
        for b in &fall.boxes {
            assert!(b.offset.abs().max_element() <= b.size * 0.5, "{}", b.offset);
            assert_eq!((b.offset.x, b.offset.y), (0.0, 0.0));
        }
    }

    #[test]
    fn a_gust_blows_along_the_wind() {
        let mut b = SnowBox::new(2000.0, 3.0, 1.0, -200.0, 0, [1, 2, 3]);
        let mut w = weather(0.2, 0.0);
        // Gusts of 0.1 × 500 cm/s toward 90°, no turbulence, no fall.
        (w[2], w[3], w[6], w[7]) = (0.1, 90.0, 0.0, 0.0);
        let mut rand = FxRand::default();
        b.update(&block(&w, false), &mut rand);
        assert!((b.target - Vec3::new(0.0, 50.0, 0.0)).length() < 1e-3, "{}", b.target);
        assert!((1.0..5.0).contains(&b.length));
        assert!((b.offset - Vec3::new(0.0, 50.0 / 60.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn the_flakes_fill_a_box_ahead_of_the_eye() {
        let mut b = SnowBox::new(2000.0, 6.0, 0.9, -200.0, 0, [11, 22, 33]);
        b.count = 300;
        let mut out = Vec::new();
        b.flakes(&VIEW, &mut out);
        assert_eq!(out.len(), 300);
        // The cube: x in [0.1, 1.1), y and z in [−0.5, 0.5) of a size.
        for f in &out {
            let u = f.pos / 2000.0;
            assert!((0.1 - 1e-5..1.1).contains(&u.x) && (-0.5 - 1e-5..0.5).contains(&u.y) && (-0.5 - 1e-5..0.5).contains(&u.z), "{u}");
            assert_eq!((f.half, f.rgba, f.clipped), (6.0, [128, 128, 128, 115], true));
        }
        // Spread over the cube, not bunched.
        let mean = out.iter().map(|f| f.pos).sum::<Vec3>() / 300.0 / 2000.0;
        assert!((mean - Vec3::new(0.6, 0.0, 0.0)).length() < 0.1, "{mean}");
        // The same flakes next frame; moved with the box, wrapped.
        let mut again = Vec::new();
        b.flakes(&VIEW, &mut again);
        assert_eq!(out, again);
        b.follow(Vec3::new(0.0, 0.0, 100.0));
        again.clear();
        b.flakes(&VIEW, &mut again);
        for (a, f) in out.iter().zip(&again) {
            let dz = (f.pos.z - a.pos.z + 100.0).rem_euclid(2000.0);
            assert!(!(0.1..=1999.9).contains(&dz), "{} {}", a.pos, f.pos);
            assert!((f.pos.x - a.pos.x).abs() < 0.01);
        }
    }

    #[test]
    fn the_haze_fades_far_away_and_by_its_left_over() {
        let mut b = SnowBox::new(2000.0, 600.0, 0.5, -100.0, 1, [5, 6, 7]);
        b.count = 200;
        let mut out = Vec::new();
        b.flakes(&VIEW, &mut out);
        let mut faded = 0;
        for f in &out {
            assert!(!f.clipped && f.half == 600.0);
            // Past 0.8 of a box deep, out over the next 0.3.
            let d = VIEW.clip_z(f.pos.x) / 2000.0;
            if d > 1.1 {
                assert_eq!(f.rgba[3], 0);
            }
            if f.rgba[3] < 64 {
                faded += 1;
            }
        }
        assert!(faded > 20 && faded < 180, "{faded}");
    }
}
