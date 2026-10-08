//! Snow on the lens (`docs/code/effects.md`, *Screen splashes*): clumps of
//! snow thrown onto the camera by a big landing puff near it, or by heavy
//! snowfall, that slide and spread over the 640 × 480 screen and fade.
//!
//! One object a view (`splash_new` `0x2F3278`, 0x1030 bytes): `+0x1C` up to
//! 30 small drops (0x3C bytes), `+0x724` up to 24 big ones (0x4C bytes;
//! room for 30), `+0x100C` the camera seen, `+0x1010` its eye last tick,
//! `+0x1020` its speed (km/h), `+0x1024` the drops pending, `+0x1028` the
//! snowfall at the camera.
//!
//! **Asking** (`splash_request` `0x2F3E40` → `splash_request_view`
//! `0x2F3F88`, from the big landing puffs): only in snow heavier than 1,
//! within 450 cm of the camera, (1 − d / 450) × clamp((km/h − 105) / 15,
//! 0, 1) × 1.1 more drops pending. **Snowfall** (`0x2F4058`, from
//! `snowfall_tick` with the camera's weather 0): heavier than 1.5, it adds
//! snow × (the camera's km/h + 10) × 0.015 / 130 a tick.
//!
//! **The tick** (`splash_tick` `0x2F3708`): the camera's speed from its
//! eye (a jump past 1000 km/h clears the lens, as a camera cut does,
//! `splash_clear_view`); the whole pending drops land at random places
//! (`splash_spawn` `0x2F3538`): with chance 0.6 a cluster of 1–2 big ones
//! (`0x2F3368`; the second × 0.7), else a small one; every drop slides
//! (pushed out from the screen's middle above 50 km/h, full at 120),
//! spreads and turns, and dies when its life ends or it leaves the screen;
//! now and then a big one drips a small one (at most twice).
//!
//! **The draw** (`splash_draw` `0x2F3B50`, the current view only): a
//! 640 × 480 orthographic view, layer 8, the opaque bucket, no depth test
//! or Z writes, no alpha test, ALPHA_1 mode 5 (the default state's): each
//! drop a turned quad through the renderer's billboards (`gfx` vtable
//! `+0x27C`, `renderer_billboards` `0x377CE0`), texture 66 `ices` for the
//! small, 67 `icel` for the big (`data/textures/effects.ssh`), coloured
//! bluish white, its alpha fading as 1 − (age / life)².

use glam::{Vec2, Vec3};

use crate::ribbon::channel;
use crate::trail::FxRand;

/// The small and big drops' textures (`gfx+0x1058`, `gfx+0x105C`).
pub const TEXTURES: [(u8, &str); 2] = [(66, "ices"), (67, "icel")];

/// The screen (`splash_draw`'s orthographic view).
pub const SCREEN: Vec2 = Vec2::new(640.0, 480.0);

/// The point the drops are pushed away from (gp+0x2548, set by the area's
/// static initialiser `0x2F68B0`): the screen's middle.
const MIDDLE: Vec2 = Vec2::new(320.0, 240.0);

/// The game's tick (1/60 s).
const TICK: f32 = 0.016_666_668;

/// The drops' two colours (`0x5040E0`, `0x5040F0`; the big ones' at
/// `0x504100`, `0x504110` are the same; set by `render_static_init`), (A,
/// R, G, B): each drop takes a random mix.
const COLOURS: [[f32; 4]; 2] = [[0.6, 0.8, 0.85, 1.0], [0.8, 0.8, 0.85, 1.0]];

/// The effects' generator's next value less 1 (gp+0xA24).
fn r(rand: &mut FxRand) -> f32 {
    rand.0 = FxRand::step(rand.0);
    f32::from_bits(rand.0) - 1.0
}

/// A random mix of the two colours.
fn colour(t: f32) -> [f32; 4] {
    std::array::from_fn(|i| COLOURS[0][i] * (1.0 - t) + COLOURS[1][i] * t)
}

/// The push out from the middle at `km/h`: 0 up to 50, 1 from 120.
fn push(kmh: f32) -> f32 {
    let f = (kmh - 50.0) / (120.0 - 50.0);
    if 0.0 <= f { f.min(1.0) } else { 0.0 }
}

/// The unit direction from the screen's middle to `pos` (0 at it).
fn outward(pos: Vec2) -> Vec2 {
    let d = pos - MIDDLE;
    let l = (d.x * d.x + d.y * d.y).sqrt();
    if l != 0.0 { d * (1.0 / l) } else { d }
}

/// `v` held to `most` pixels a tick.
fn hold(v: Vec2, most: f32) -> Vec2 {
    let l = (v.x * v.x + v.y * v.y).sqrt();
    if most < l { v * (1.0 / l) * most } else { v }
}

/// Whether a drop of half-size `half` at `pos` is still on the screen.
fn on_screen(pos: Vec2, half: Vec2) -> bool {
    0.0 < pos.x + half.x && pos.x - half.x < SCREEN.x && 0.0 < pos.y + half.y && pos.y - half.y < SCREEN.y
}

/// A small drop (0x3C bytes): `+0x04` the place, `+0x0C` the half-sizes,
/// `+0x14` the velocity (pixels a tick), `+0x1C` the age and `+0x20` the
/// life (s), `+0x24` the colour, `+0x34` the angle and `+0x38` its turn
/// over the life (degrees).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Small {
    pub pos: Vec2,
    pub half: Vec2,
    pub vel: Vec2,
    pub age: f32,
    pub life: f32,
    pub colour: [f32; 4],
    pub angle: f32,
    pub spin: f32,
}

impl Small {
    /// `0x2F22C0(drop, place, size)`: half-sizes from 4 up to the size's,
    /// a life of 6–9 s, at rest.
    fn new(pos: Vec2, size: Vec2, rand: &mut FxRand) -> Self {
        let (r1, r2) = (r(rand), r(rand));
        let x = 4.0 + (size.x - 4.0) * r1;
        let t = x + -10.0 + 20.0 * r2;
        let y = if 4.0 <= t { t.min(size.y) } else { 4.0 };
        let life = 6.0 + 3.0 * r(rand);
        let angle = r(rand) * 360.0;
        let spin = -360.0 + 720.0 * r(rand);
        Small { pos, half: Vec2::new(x, y), vel: Vec2::ZERO, age: 0.0, life, colour: colour(r(rand)), angle, spin }
    }

    /// `splash_small_tick` (`0x2F2538`) at the camera's `kmh`: false once
    /// it dies.
    fn tick(&mut self, kmh: f32, rand: &mut FxRand) -> bool {
        self.age += TICK;
        self.vel.x += -0.03 + 0.06 * r(rand);
        self.vel.y += -0.01 + 0.05 * r(rand);
        let d = outward(self.pos);
        let k = push(kmh);
        let (r3, r4) = (r(rand), r(rand));
        let p = 0.02 + 0.05 * r3;
        self.vel.y += d.y * k * p;
        self.vel.x += d.x * k * p;
        self.half.x += -0.03 + 0.1 * r4;
        self.half.y += -0.03 + 0.1 * r(rand);
        self.vel = hold(self.vel, 6.0);
        // Each axis moves a random share of the velocity (gp+0x11EC 0 to
        // gp+0x11F0 1).
        self.pos.x += self.vel.x * r(rand);
        self.pos.y += self.vel.y * r(rand);
        self.age < self.life && on_screen(self.pos, self.half)
    }
}

/// A big drop (0x4C bytes): `+0x00` the drips it has made, `+0x08` the
/// place, `+0x10` the half-sizes, `+0x18` the velocity, `+0x20` the age,
/// `+0x24` the life, `+0x28` the colour, `+0x38` the angle, `+0x3C` its
/// turn, `+0x40` the time to a new pull and `+0x44` the pull.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Big {
    pub drips: i32,
    pub pos: Vec2,
    pub half: Vec2,
    pub vel: Vec2,
    pub age: f32,
    pub life: f32,
    pub colour: [f32; 4],
    pub angle: f32,
    pub spin: f32,
    pub timer: f32,
    pub pull: Vec2,
}

impl Big {
    /// `0x2F2A98(drop, place, n)`: half-sizes 6–10, × 0.7 for each before
    /// it in its cluster, a life of 8–12 s.
    fn new(pos: Vec2, n: usize, rand: &mut FxRand) -> Self {
        let (r1, r2) = (r(rand), r(rand));
        let mut x = 6.0 + (10.0 - 6.0) * r1;
        let t = x + -15.0 + 30.0 * r2;
        let mut y = if 6.0 <= t { t.min(10.0) } else { 6.0 };
        for _ in 0..n {
            x *= 0.7;
            y *= 0.7;
        }
        let life = 8.0 + (12.0 - 8.0) * r(rand);
        let colour = colour(r(rand));
        let angle = r(rand) * 360.0;
        let spin = -360.0 + 720.0 * r(rand);
        Big { drips: 0, pos, half: Vec2::new(x, y), vel: Vec2::ZERO, age: 0.0, life, colour, angle, spin, timer: 0.0, pull: Vec2::ZERO }
    }

    /// `0x2F2D58` at the camera's `kmh`: a new random pull every 1.5–4 s,
    /// mostly down; false once it dies.
    fn tick(&mut self, kmh: f32, rand: &mut FxRand) -> bool {
        self.timer -= TICK;
        self.age += TICK;
        if self.timer < 0.0 {
            self.timer = 1.5 + (4.0 - 1.5) * r(rand);
            self.pull.x = -0.01 + 0.02 * r(rand);
            self.pull.y = 0.025 * r(rand);
        }
        self.vel += self.pull;
        let d = outward(self.pos);
        let k = push(kmh);
        let (r4, r5) = (r(rand), r(rand));
        let p = 0.02 + 0.0 * r4;
        self.vel.y += d.y * k * p;
        self.vel.x += d.x * k * p;
        self.half.x += -0.05 + 0.15 * r5;
        self.half.y += -0.05 + 0.15 * r(rand);
        self.vel = hold(self.vel, 5.0);
        self.pos += self.vel;
        self.age < self.life && on_screen(self.pos, self.half)
    }
}

/// A drop as the billboards draw it: the quad's corners on the screen in
/// strip order (S, T of (0, 0), (1, 0), (0, 1), (1, 1)), its flat colour
/// (the GS's R, G, B, A, 128 as 1.0) and its texture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub corners: [Vec2; 4],
    pub rgba: [u8; 4],
    pub texture: u8,
}

/// `renderer_billboards` for one drop under the identity view: the axes
/// turned by the angle (degrees, its turn over the life by `t`, the age
/// over the life), each × its half-size, the alpha × (1 − t²).
fn sprite(pos: Vec2, half: Vec2, colour: [f32; 4], t: f32, turn: f32, texture: u8) -> Sprite {
    let (s, c) = (turn * 0.017_453_294).sin_cos();
    let a = Vec2::new(c, s) * half.x;
    let b = Vec2::new(-s, c) * half.y;
    let [alpha, red, green, blue] = colour;
    Sprite {
        corners: [pos - a - b, pos + a - b, pos - a + b, pos + a + b],
        rgba: [channel(red, 128.0), channel(green, 128.0), channel(blue, 128.0), channel(alpha * (1.0 - t * t), 128.0)],
        texture,
    }
}

/// One view's lens.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Splash {
    pub small: Vec<Small>,
    pub big: Vec<Big>,
    /// `+0x100C`: the eye has been seen since the last clear.
    pub seen: bool,
    pub eye: Vec3,
    /// `+0x1020`: the camera's speed (km/h).
    pub speed: f32,
    /// `+0x1024`: the drops pending.
    pub pending: f32,
    /// `+0x1028`: the snowfall at the camera (its weather 0).
    pub snow: f32,
}

impl Splash {
    /// `0x2F36F0` (the object's reset, vtable `+0x74`): a clear lens.
    pub fn clear(&mut self) {
        self.snow = 0.0;
        self.seen = false;
        self.pending = 0.0;
        self.small.clear();
        self.big.clear();
    }

    /// `splash_request_view`: an impact of `strength` (cm/s) at `place`.
    pub fn request(&mut self, strength: f32, place: Vec3) {
        let f = 1.0 - (self.eye - place).length() / 450.0;
        if 0.0 < f && 1.0 < self.snow {
            let k = (strength * 0.036 - 105.0) / (120.0 - 105.0);
            let k = if 0.0 <= k { k.min(1.0) } else { 0.0 };
            self.pending += f * k * 1.1;
        }
    }

    /// `0x2F4058` (from `snowfall_tick`): the snowfall at the camera.
    pub fn snowfall(&mut self, snow: f32) {
        self.snow = snow;
        if 1.5 < snow {
            self.pending += snow * (self.speed + 10.0) * 0.015 * 0.007_692_307_7;
        }
    }

    /// `0x2F34D0`: a small drop, while there is room for one.
    fn add_small(&mut self, pos: Vec2, size: Vec2, rand: &mut FxRand) {
        if self.small.len() < 30 {
            self.small.push(Small::new(pos, size, rand));
        }
    }

    /// `0x2F3368`: `n` big drops about `pos`, while there is room.
    fn add_cluster(&mut self, pos: Vec2, n: usize, rand: &mut FxRand) {
        for i in 0..n {
            if self.big.len() < 24 {
                let x = pos.x + -18.0 + 36.0 * r(rand);
                let y = pos.y + -14.0 + 28.0 * r(rand);
                self.big.push(Big::new(Vec2::new(x, y), i, rand));
            }
        }
    }

    /// `splash_spawn`: the whole pending drops onto the screen.
    fn spawn(&mut self, rand: &mut FxRand, clock: &mut impl FnMut() -> u32) {
        let mut n = self.pending as i32;
        self.pending -= n as f32;
        while 0 < n {
            let pos = Vec2::new(r(rand) * 640.0, r(rand) * 480.0);
            if r(rand) < 0.6 {
                // 1 + rand_clock % (3 − 1), unsigned.
                let count = (1 + clock() % 2) as i32;
                n -= count;
                self.add_cluster(pos, count as usize, rand);
            } else {
                n -= 1;
                self.add_small(pos, Vec2::splat(6.0), rand);
            }
        }
    }

    /// `splash_tick` with the view's camera eye (game cm), the effects'
    /// generator and `rand_clock`.
    pub fn tick(&mut self, eye: Vec3, rand: &mut FxRand, clock: &mut impl FnMut() -> u32) {
        if self.seen {
            self.speed = (eye - self.eye).length() * 59.999_996 * 0.036;
        } else {
            self.speed = 0.0;
            self.seen = true;
        }
        if 1000.0 < self.speed {
            self.clear();
            self.speed = 0.0;
        }
        self.eye = eye;
        self.spawn(rand, clock);
        let kmh = self.speed;
        let mut i = 0;
        while i < self.small.len() {
            if self.small[i].tick(kmh, rand) {
                i += 1;
            } else {
                self.small.swap_remove(i);
            }
        }
        // Now and then (chance 0.01 × the big drops / 24) one of them drips.
        let fraction = f32::from_bits(clock() & 0x7F_FFFF | 0x3F80_0000) - 1.0;
        let mut drip = None;
        if fraction * self.big.len() as f32 / 24.0 < 0.01 && !self.big.is_empty() {
            drip = Some((clock() % self.big.len() as u32) as usize);
        }
        let mut i = 0;
        while i < self.big.len() {
            if !self.big[i].tick(kmh, rand) {
                self.big.swap_remove(i);
                continue;
            }
            if drip == Some(i) && self.big[i].drips < 2 {
                self.big[i].drips += 1;
                let size = self.big[i].half * 0.6;
                if 4.0 < size.x && 4.0 < size.y {
                    let pos = self.big[i].pos;
                    self.add_small(pos, size, rand);
                }
            }
            i += 1;
        }
    }

    /// `splash_draw`'s sprites in the order the draw list sends them: the
    /// big drops' records (the higher texture) before the small ones', each
    /// texture's in the order drawn.
    pub fn sprites(&self) -> Vec<Sprite> {
        let big = self.big.iter().map(|d| {
            let t = d.age / d.life;
            sprite(d.pos, d.half, d.colour, t, d.angle + t * d.spin, TEXTURES[1].0)
        });
        let small = self.small.iter().map(|d| {
            let t = d.age / d.life;
            sprite(d.pos, d.half, d.colour, t, d.angle + t * d.spin, TEXTURES[0].0)
        });
        big.chain(small).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> impl FnMut() -> u32 {
        let mut s = 0x1234_5678u32;
        move || {
            s = s.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            s
        }
    }

    #[test]
    fn light_snow_takes_no_requests() {
        let mut s = Splash { snow: 0.3, ..Default::default() };
        s.request(5000.0, Vec3::new(100.0, 0.0, 0.0));
        assert_eq!(s.pending, 0.0);
        s.snow = 2.0;
        s.request(5000.0, Vec3::new(100.0, 0.0, 0.0));
        // (1 − 100/450) × 1 × 1.1.
        assert!((s.pending - (1.0 - 100.0 / 450.0) * 1.1).abs() < 1e-6);
        // Too slow (below 105 km/h) or too far, nothing.
        let before = s.pending;
        s.request(2900.0, Vec3::ZERO);
        s.request(5000.0, Vec3::new(500.0, 0.0, 0.0));
        assert_eq!(s.pending, before);
    }

    #[test]
    fn pending_drops_land_and_fade() {
        let (mut rand, mut clock) = (FxRand::default(), clock());
        let mut s = Splash { pending: 5.5, ..Default::default() };
        s.tick(Vec3::ZERO, &mut rand, &mut clock);
        assert!((s.pending - 0.5).abs() < 1e-6);
        assert!(s.small.len() + s.big.len() >= 3);
        assert!(s.small.len() <= 30 && s.big.len() <= 24);
        for d in &s.small {
            assert!(d.half.x >= 3.9 && d.life >= 6.0 && d.life < 9.0);
        }
        for d in &s.big {
            assert!(d.half.x <= 10.1 && d.life >= 8.0 && d.life < 12.0);
        }
        // Standing still, everything is gone within 21 s (a big drop lives
        // up to 12 s, and a drip it makes at the end up to 9 more).
        for _ in 0..21 * 60 + 1 {
            s.tick(Vec3::ZERO, &mut rand, &mut clock);
        }
        assert!(s.small.is_empty() && s.big.is_empty());
    }

    #[test]
    fn a_camera_jump_clears_the_lens() {
        let (mut rand, mut clock) = (FxRand::default(), clock());
        let mut s = Splash { pending: 3.0, ..Default::default() };
        s.tick(Vec3::ZERO, &mut rand, &mut clock);
        assert!(!s.small.is_empty() || !s.big.is_empty());
        // 600 cm in a tick is 1296 km/h.
        s.tick(Vec3::new(600.0, 0.0, 0.0), &mut rand, &mut clock);
        assert!(s.small.is_empty() && s.big.is_empty());
        assert_eq!(s.speed, 0.0);
    }

    #[test]
    fn heavy_snow_fills_the_lens_with_speed() {
        let mut s = Splash { speed: 100.0, ..Default::default() };
        s.snowfall(1.0);
        assert_eq!(s.pending, 0.0);
        s.snowfall(2.0);
        assert!((s.pending - 2.0 * 110.0 * 0.015 / 130.0).abs() < 1e-6);
    }

    #[test]
    fn sprites_turn_and_fade() {
        let d = Small { pos: Vec2::new(100.0, 100.0), half: Vec2::new(6.0, 4.0), vel: Vec2::ZERO, age: 3.0, life: 6.0, colour: [0.8, 0.8, 0.85, 1.0], angle: 90.0, spin: 0.0 };
        let s = Splash { small: vec![d], ..Default::default() };
        let sp = s.sprites()[0];
        assert_eq!(sp.texture, 66);
        // Turned a quarter: the first axis points down the screen.
        assert!((sp.corners[0] - Vec2::new(104.0, 94.0)).length() < 1e-3);
        assert!((sp.corners[3] - Vec2::new(96.0, 106.0)).length() < 1e-3);
        // Alpha 0.8 × (1 − ¼) of 128.
        assert_eq!(sp.rgba, [102, 108, 128, 76]);
    }
}
