//! The sun, its lens flares and the light glows (`LensFX`;
//! `docs/code/effects.md`, *The sun, glows and lens flares*).
//!
//! Each tick the camera's effects record (view 6, `+0x14`) asks the
//! WorldPainter's Sun layer at the eye's (x, y) ([`SunQuery::at`]). The
//! world's draw hands `LensFX` the type-8 octree objects (the halos, kind-7
//! blocks) of the cells in view; per view `lensfx_view_update` (`0x2E3060`)
//! places the sun (`sun_update` `0x2F4AE0`, [`sun`]) and each glow
//! (`lensfx_glow_update` `0x2E2828`, [`glow`]) on the 512 × 512 frame, and
//! `lensfx_view_draw` (`0x2E31A0`) draws them: the sun and its nine flares
//! (`sun_draw` `0x2F4730`, `sun_draw_flares` `0x2F43B8`) as additive sprites
//! on layer 8, the glows as additive billboards on layer 7. After the frame
//! (`lensfx_after_frame` `0x2E2E58`) the GS's Z buffer under a small
//! rectangle round the sun and round each near glow is read back, and the
//! fraction of its pixels where nothing is nearer is that one's visibility
//! ([`DepthTest::visibility`]), which scales its alpha.

use glam::{Vec2, Vec3, Vec4};
use ssx3_formats::world::halo::Halo;
use ssx3_formats::world::painter::{self, Painter, Record};

use crate::fog::{FIRST, Projection};

/// The frame's side in pixels: the game draws its 4:3 picture into a
/// 512 × 512 frame (`0x3760B8`).
pub const FRAME: f32 = 512.0;

/// One view over the whole frame: its viewport (x, y, w, h) in pixels.
pub const VIEWPORT: [f32; 4] = [0.0, 0.0, FRAME, FRAME];

/// Degrees to radians (`[gp−0x38C8]`).
const DEG: f32 = 0.017453294;

/// The sun's azimuth and elevation when the setting gives 0 for both:
/// 107° and 16° (`[gp−0x38C4]`, `[gp−0x38C0]`).
const DEFAULT_AZIMUTH: f32 = 1.8675025;
const DEFAULT_ELEVATION: f32 = 0.2792527;

/// How far before the far plane the sun sits (cm).
const SUN_BACK: f32 = 500.0;

/// The glows queued per view (`0x2E2CD0`'s 0x3000-byte queue of 0x30-byte
/// slots).
pub const GLOWS: usize = 256;

/// The textures `LensFX` draws with, by the renderer's index (`gfx+0xF50` +
/// 4k; all in `data/textures/effects.ssh`).
pub fn texture_name(index: i32) -> Option<&'static str> {
    match index {
        45 => Some("lens"),
        51 => Some("sun1"),
        52 => Some("sun2"),
        53 => Some("shal"),
        54 => Some("mhal"),
        _ => None,
    }
}

/// The Sun setting a query keeps (type 9, `wp_sun_new` `0x2BC638`, vtable
/// `0x484070`, 0x50 bytes: the distance moved, the vtable, then each value's
/// current and target pair from `+0x08`; the getters `0x2C1288`–`0x2C12C8`
/// give the current ones, read through `0x2EDD98`–`0x2EDFD8`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sun {
    /// Value 0: the elevation (degrees).
    pub elevation: f32,
    /// Value 1: the azimuth (degrees, from the x axis toward y).
    pub azimuth: f32,
    /// Values 2–4: the sun sprite's colour.
    pub colour: [f32; 3],
    /// Value 5: the sun sprite's alpha.
    pub intensity: f32,
    /// Value 6, an int: the texture, 51 + it (0 `sun1`, 1 `sun2`); −1 no
    /// sun.
    pub texture: i32,
    /// Value 7: the flares' alpha.
    pub flare: f32,
    /// Value 8: half the sun sprite's side (frame pixels; 1 means 320).
    pub size: f32,
}

impl Default for Sun {
    /// `wp_sun_new`'s values, also its reset's (`0x2BDED0`).
    fn default() -> Self {
        Sun { elevation: 0.0, azimuth: 0.0, colour: [1.0; 3], intensity: 1.0, texture: 0, flare: 1.0, size: 1.0 }
    }
}

impl Sun {
    /// A record's values (data words 1–9, the seventh an int).
    fn from_record(r: &Record) -> Option<Sun> {
        Some(Sun {
            elevation: r.value(1)?,
            azimuth: r.value(2)?,
            colour: [r.value(3)?, r.value(4)?, r.value(5)?],
            intensity: r.value(6)?,
            texture: r.int(7)?,
            flare: r.value(8)?,
            size: r.value(9)?,
        })
    }

    /// `wp_sun_blend` (`0x2BD0A0`): each float f² × the record's + (1 − f²)
    /// × its own; the texture the same in floats, truncated to an int (so a
    /// blend never moves it unless it snaps).
    fn blend(&mut self, f2: f32, t: &Sun) {
        let g = 1.0 - f2;
        let mix = |v: &mut f32, t: f32| *v = f2 * t + g * *v;
        mix(&mut self.elevation, t.elevation);
        mix(&mut self.azimuth, t.azimuth);
        for (v, t) in self.colour.iter_mut().zip(t.colour) {
            mix(v, t);
        }
        mix(&mut self.intensity, t.intensity);
        self.texture = (f2 * t.texture as f32 + g * self.texture as f32) as i32;
        mix(&mut self.flare, t.flare);
        mix(&mut self.size, t.size);
    }

    /// `sun_update`'s direction toward the sun (game axes, unit): (cos az
    /// cos el, sin az cos el, sin el), with 107° and 16° when both angles
    /// are 0.
    pub fn direction(&self) -> Vec3 {
        let (mut az, mut el) = (self.azimuth * DEG, self.elevation * DEG);
        if az == 0.0 && el == 0.0 {
            (az, el) = (DEFAULT_AZIMUTH, DEFAULT_ELEVATION);
        }
        Vec3::new(az.cos() * el.cos(), az.sin() * el.cos(), el.sin())
    }

    /// `sun_draw`'s half side: the size, 320 when it is 1.
    pub fn half_size(&self) -> f32 {
        if self.size == 1.0 { 320.0 } else { self.size }
    }
}

/// The camera record's Sun query (`+0x14`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunQuery {
    pub sun: Sun,
    moved: f32,
    last: (f32, f32),
}

impl Default for SunQuery {
    fn default() -> Self {
        SunQuery { sun: Sun::default(), moved: FIRST, last: (0.0, 0.0) }
    }
}

impl SunQuery {
    /// The next query snaps (`wp_queries_restart`, `0x2C0110`).
    pub fn restart(&mut self) {
        self.moved = FIRST;
    }

    /// `wp_query_at` (`0x2C04A0`) with the record's own rate, on the
    /// location's WorldPainter: the distance moved added (not on the first
    /// query); with a Sun record under (x, y), values equal to it
    /// (`0x2BDA60`: all nine) zero the distance, the first query snaps, a
    /// rate r ≥ 0 snaps once the query has moved r, else it blends by r²
    /// ([`Sun::blend`]); a record of another type leaves it. No block, layer
    /// or record resets it (`0x2BDED0`): the defaults, the distance 0.
    pub fn at(&mut self, painter: Option<&Painter>, x: f32, y: f32) -> Sun {
        let first = self.moved == FIRST;
        if !first {
            self.moved += ((self.last.0 - x) * (self.last.0 - x) + (self.last.1 - y) * (self.last.1 - y)).sqrt();
        }
        self.last = (x, y);
        let Some(record) = painter.and_then(|p| p.layer(painter::setting::SUN)).and_then(|l| l.record(x, y)) else {
            self.sun = Sun::default();
            self.moved = 0.0;
            return self.sun;
        };
        if record.kind != painter::setting::SUN as u32 {
            return self.sun;
        }
        let (Some(rate), Some(target)) = (record.rate(), Sun::from_record(record)) else { return self.sun };
        if self.sun == target {
            self.moved = 0.0;
        }
        let f = if first {
            self.moved = 0.0;
            -1.0
        } else if rate >= 0.0 && rate <= self.moved {
            self.moved = 0.0;
            1.0
        } else {
            -rate
        };
        self.sun.blend(f * f, &target);
        self.sun
    }
}

/// The camera as `LensFX` reads it (game axes, cm): the eye, its right, up
/// and forward axes, the near and far planes, and the projection to the
/// port's clip space (x, y in ±w on screen, depth z from w at the near
/// plane to 0 at the far one).
pub struct Camera<F: Fn(Vec3) -> Vec4> {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub near: f32,
    pub far: f32,
    pub to_clip: F,
    /// The view's viewport on the frame (x, y, w, h in pixels, `gfx`
    /// vtable `+0xE4`): [`VIEWPORT`] with one view; each half with two.
    pub viewport: [f32; 4],
    /// Whether the sprites' corners take whole pixels of the frame, as the
    /// game's (`+0x2E4` truncates): true where the port draws at the
    /// frame's own size; at a finer resolution a frame pixel spans several
    /// of the port's, and the corners are placed unrounded (each corner
    /// truncated on its own makes the sides and the turn step frame to
    /// frame as the point moves). The depth tests always take whole pixels.
    pub whole_pixels: bool,
}

impl<F: Fn(Vec3) -> Vec4> Camera<F> {
    /// The renderer's view test (`gfx` vtable `+0x2DC`, `0x37D728`): the
    /// point's clip codes against the viewport and the depth range all
    /// clear.
    fn on_screen(clip: Vec4) -> bool {
        clip.w > 0.0 && clip.x.abs() <= clip.w && clip.y.abs() <= clip.w && clip.z >= 0.0 && clip.z <= clip.w
    }

    /// Where a point falls on the frame (`+0x2E4`, `0x37D860`): whole pixels
    /// from the frame's top left (the GS's coordinate less 2048 − half the
    /// frame), truncated; `to_clip` is the view's, so its clip space spans
    /// the viewport.
    fn pixel(&self, p: Vec3) -> Vec2 {
        self.place(p).trunc()
    }

    /// Where a point falls on the frame, in pixels unrounded.
    fn place(&self, p: Vec3) -> Vec2 {
        let c = (self.to_clip)(p);
        let ndc = Vec2::new(c.x, c.y) / c.w;
        let [x, y, w, h] = self.viewport;
        Vec2::new(x + (ndc.x + 1.0) * 0.5 * w, y + (1.0 - ndc.y) * 0.5 * h)
    }

    /// Where a sprite's point is drawn: [`Camera::pixel`], or unrounded
    /// ([`Camera::whole_pixels`]).
    fn drawn(&self, p: Vec3) -> Vec2 {
        if self.whole_pixels { self.pixel(p) } else { self.place(p) }
    }
}

/// A depth read-back (`lensfx_visibility` `0x2EC1A0`): the test rectangle
/// (x, y, w, h) whose pixels count, and the rectangle read from the Z buffer,
/// moved inside the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthTest {
    pub test: [f32; 4],
    pub read: [f32; 4],
}

/// Held at 0 and below `hi`, as the updates hold the read rectangle.
fn hold(v: f32, hi: f32) -> f32 {
    if 0.0 <= v { if v < hi { v } else { hi } } else { 0.0 }
}

impl DepthTest {
    /// `sun_update`'s: 16 × 16 round the sun, the read rectangle held to x
    /// below the viewport's x + w − 16 and y below its x + h − 16 (the
    /// viewport's x where its y belongs: the same for a view at the frame's
    /// corner).
    pub fn sun(at: Vec2, viewport: [f32; 4]) -> Self {
        let test = [at.x - 8.0, at.y - 8.0, 16.0, 16.0];
        let read = [hold(test[0], viewport[0] + viewport[2] - 16.0), hold(test[1], viewport[0] + viewport[3] - 16.0), 16.0, 16.0];
        DepthTest { test, read }
    }

    /// `lensfx_glow_update`'s, for a glow at depth `z` (the Z buffer's
    /// value × 2^−24): w = z × 800 and h = z × 400, truncated, held to 1–16
    /// and 1–8, centred on the glow (half w and h rounded down); read 16 × 8
    /// round it, held inside the viewport.
    pub fn glow(at: Vec2, z: f32, viewport: [f32; 4]) -> Self {
        let w = ((z * 800.0) as i32).clamp(1, 16);
        let h = ((z * 400.0) as i32).clamp(1, 8);
        let test = [at.x - (w >> 1) as f32, at.y - (h >> 1) as f32, w as f32, h as f32];
        let read = [hold(at.x - 8.0, viewport[0] + viewport[2] - 16.0), hold(at.y - 4.0, viewport[1] + viewport[3] - 8.0), 16.0, 8.0];
        DepthTest { test, read }
    }

    /// The fraction of the test rectangle's pixels (those of the read
    /// rectangle that lie in it) where `visible` holds (the Z buffer no
    /// nearer than the point); when the screen's edge cut some off, the
    /// fraction beyond half the area, held at 0.
    pub fn visibility(&self, mut visible: impl FnMut(i32, i32) -> bool) -> f32 {
        let [tx, ty, tw, th] = self.test.map(|v| v as i32);
        let [rx, ry, rw, rh] = self.read.map(|v| v as i32);
        let (mut total, mut seen) = (0.0f32, 0.0f32);
        for y in ry..ry + rh {
            for x in rx..rx + rw {
                if x >= tx && x < tx + tw && y >= ty && y < ty + th {
                    total += 1.0;
                    if visible(x, y) {
                        seen += 1.0;
                    }
                }
            }
        }
        let area = self.test[2] * self.test[3];
        if total == area {
            seen / total
        } else {
            let half = area * 0.5;
            ((seen - half) / half).max(0.0)
        }
    }
}

/// A sprite on the frame: its corners (pixels) in the order of their
/// texture corners (u0, v0), (u1, v0), (u0, v1), (u1, v1), its R, G, B as
/// the GS's bytes, and its alpha before the visibility as two factors (the
/// byte is ⌊a × visibility × b × 128⌋).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub corners: [Vec2; 4],
    pub uv: [Vec2; 2],
    pub rgb: [u8; 3],
    pub alpha: [f32; 2],
    pub texture: &'static str,
}

/// The vertex colour's bytes as the renderer packs them (`renderer_sprite`
/// `0x377830`, `renderer_billboards` `0x377CE0`): each of R, G, B × 128
/// truncated, OR'ed into the word at bits 0, 8 and 16.
pub fn gs_rgb(c: [f32; 3]) -> [u8; 3] {
    let word = (c[0] * 128.0) as i32 as i64 | ((c[1] * 128.0) as i32 as i64) << 8 | ((c[2] * 128.0) as i32 as i64) << 16;
    [word as u8, (word >> 8) as u8, (word >> 16) as u8]
}

/// `renderer_sprite`'s corners: the centre less and plus the half side,
/// (0, 0) of the texture at the first.
fn square(centre: Vec2, half: f32) -> [Vec2; 4] {
    [centre + Vec2::new(-half, -half), centre + Vec2::new(half, -half), centre + Vec2::new(-half, half), centre + Vec2::new(half, half)]
}

/// The nine flare elements (`sun_flares_init` `0x2F4108`): the quadrant of
/// `lens` (a 2 × 2 atlas), where along the line from the screen's centre
/// through the sun (0 the centre, 1 the sun), the size (× 300 pixels to a
/// half side) and the colour as the sprite reads it, (A, R, G, B) (the
/// static initialiser `0x2F68B0` fills them at `0x4FA580` + 0x20k from
/// `[gp−0x3898]`… and 1.0).
pub const FLARES: [(u32, f32, f32, [f32; 4]); 9] = [
    (1, 1.3, 0.04, [0.499868, 1.0, 1.0, 0.0]),
    (3, 0.5954133, 0.03453768, [0.129517, 1.0, 1.0, 0.0]),
    (0, 0.5, 0.2, [0.224269, 0.940231, 0.542506, 0.000403]),
    (2, 0.2, 0.02507705, [0.465208, 0.321705, 0.994344, 0.0]),
    (0, 0.0, 0.04, [0.177926, 1.0, 1.0, 0.0]),
    (0, -0.5141516, 0.06998096, [0.441174, 0.413886, 0.321126, 0.439824]),
    (1, -0.40145567, 0.03011895, [0.500997, 0.248496, 1.0, 1.0]),
    (3, -0.61608493, 0.04, [0.276873, 0.639562, 0.134239, 0.0]),
    (1, -1.0, 0.02068922, [0.893644, 0.526347, 0.505145, 0.86873]),
];

/// A quadrant's texture corners (`sun_draw_flares`): 0 the top left, 1 the
/// top right, 2 the bottom left, 3 the bottom right; any other the left
/// half.
fn quadrant(q: u32) -> [Vec2; 2] {
    match q {
        0 => [Vec2::new(0.0, 0.0), Vec2::new(0.5, 0.5)],
        1 => [Vec2::new(0.5, 0.0), Vec2::new(1.0, 0.5)],
        2 => [Vec2::new(0.0, 0.5), Vec2::new(0.5, 1.0)],
        3 => [Vec2::new(0.5, 0.5), Vec2::new(1.0, 1.0)],
        _ => [Vec2::new(0.0, 0.0), Vec2::new(0.5, 1.0)],
    }
}

/// The sun this frame: its sprites (the sun, then the flares), its depth
/// test and the point tested (game cm).
#[derive(Debug, Clone, PartialEq)]
pub struct SunDraw {
    pub sprites: Vec<Sprite>,
    pub test: DepthTest,
    pub point: Vec3,
}

/// `sun_update` and `sun_draw`: no sun for texture −1 or a sun off the
/// screen; else the sun at the far plane less 500 cm along its direction
/// from the eye, its test rectangle, and the sprites: the sun, half its
/// side [`Sun::half_size`], its colour, alpha visibility × intensity; the
/// flares (`flare` the view-6 record's value 7), each at the screen's
/// centre + (sun − centre) × its place, `lens`'s quadrant, half its side its
/// size × 300, its colour, alpha its A × visibility × `flare`. `sun_draw`
/// draws nothing, the flares neither, unless the sun's alpha is above 0:
/// no sprites with an intensity of 0 or less (the visibility's share is the
/// shader's).
pub fn sun<F: Fn(Vec3) -> Vec4>(sun: &Sun, flare: f32, camera: &Camera<F>) -> Option<SunDraw> {
    if sun.texture == -1 {
        return None;
    }
    let point = camera.eye + sun.direction() * (camera.far - SUN_BACK);
    if !Camera::<F>::on_screen((camera.to_clip)(point)) {
        return None;
    }
    let at = camera.pixel(point);
    let drawn = camera.drawn(point);
    let mut sprites = Vec::new();
    if sun.intensity <= 0.0 {
        return Some(SunDraw { sprites, test: DepthTest::sun(at, camera.viewport), point });
    }
    if let Some(texture) = texture_name(sun.texture + 51) {
        let uv = [Vec2::ZERO, Vec2::ONE];
        sprites.push(Sprite { corners: square(drawn, sun.half_size()), uv, rgb: gs_rgb(sun.colour), alpha: [1.0, sun.intensity], texture });
    }
    let centre = Vec2::splat(FRAME * 0.5);
    for (q, place, size, c) in FLARES {
        let uv = quadrant(q);
        let half = size * 300.0;
        sprites.push(Sprite { corners: square(centre + (drawn - centre) * place, half), uv, rgb: gs_rgb([c[1], c[2], c[3]]), alpha: [c[0], flare], texture: "lens" });
    }
    Some(SunDraw { sprites, test: DepthTest::sun(at, camera.viewport), point })
}

/// A glow's kind (the halo's flags & 0x70; `lensfx_glow_update`,
/// `lensfx_glow_draw`): its texture, half its side (cm) and how far toward
/// the camera its depth is tested (cm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowKind {
    pub texture: &'static str,
    pub size: f32,
    pub test: f32,
}

/// 0x10 `shal` 180 cm tested at 100; 0x20 `mhal` 100 at 80; 0x40 `shal`
/// 350 at 200. Any other draws with size 0: nothing.
pub fn glow_kind(flags: u32) -> Option<GlowKind> {
    match flags & 0x70 {
        0x10 => Some(GlowKind { texture: "shal", size: 180.0, test: 100.0 }),
        0x20 => Some(GlowKind { texture: "mhal", size: 100.0, test: 80.0 }),
        0x40 => Some(GlowKind { texture: "shal", size: 350.0, test: 200.0 }),
        _ => None,
    }
}

/// The depth past which a glow isn't read back: the Z buffer's value ×
/// 2^−24 (`[gp−0x3A48]`) at most 0.005 (`[gp−0x3A44]`; about 50 m on the
/// game's 30 cm near plane).
pub const GLOW_NEAR: f32 = 0.005;

/// A view depth's Z buffer value × 2^−24, as `lensfx_glow_update` reads
/// the projected point's (the 24-bit Z held to 0–0xFFFFFF).
pub fn glow_depth(projection: &Projection, view_depth: f32) -> f32 {
    projection.z(view_depth).clamp(0, 0xFF_FFFF) as f32 * f32::from_bits(0x3380_0001)
}

/// The glow's turn: ((x − the viewport's x) × 2 / its w − 1) × π/2
/// (`[gp−0x3A40]`), from −90° at the screen's left to 90° at its right.
pub fn glow_angle(x: f32, viewport: [f32; 4]) -> f32 {
    let d = x - viewport[0];
    ((d + d) / viewport[2] - 1.0) * 1.5707964
}

/// `renderer_billboards`' two axes, the camera's right and up turned by
/// the angle: cos a R + sin a U and −sin a R + cos a U.
pub fn billboard_axes(angle: f32, right: Vec3, up: Vec3) -> (Vec3, Vec3) {
    let (s, c) = angle.sin_cos();
    (right * c + up * s, right * -s + up * c)
}

/// `renderer_billboards`' corners from the frame points of the centre and
/// of the centre moved half a side along each axis (d1, d2 their offsets):
/// c − d1 − d2, c + d1 − d2, c − d1 + d2, c + d1 + d2.
pub fn billboard(c: Vec2, p1: Vec2, p2: Vec2) -> [Vec2; 4] {
    let (d1, d2) = (p1 - c, p2 - c);
    [c - d1 - d2, c + d1 - d2, c - d1 + d2, c + d1 + d2]
}

/// A glow this frame: its billboard (alpha 1, or its visibility when read
/// back), the read-back when the glow is near, and the point it tests: its
/// own place (an untested glow is drawn depth-tested GEQUAL at it) or that
/// moved toward the camera.
#[derive(Debug, Clone, PartialEq)]
pub struct GlowDraw {
    pub sprite: Sprite,
    pub test: Option<DepthTest>,
    pub point: Vec3,
}

/// `lensfx_glow_update` and `lensfx_glow_draw` for one halo: none for a
/// kind that draws nothing or a halo off the screen; else its billboard
/// (half its side the kind's size, turned by [`glow_angle`], its colour
/// normalised, `(0, 0)`–`(1, 1)` of the texture, drawn twice); near
/// ([`glow_depth`] above [`GLOW_NEAR`]) its read-back, tested at its place
/// moved the kind's test distance against the camera's forward axis.
pub fn glow<F: Fn(Vec3) -> Vec4>(halo: &Halo, camera: &Camera<F>) -> Option<GlowDraw> {
    let kind = glow_kind(halo.flags)?;
    let p = Vec3::from_array(halo.position);
    if !Camera::<F>::on_screen((camera.to_clip)(p)) {
        return None;
    }
    let at = camera.pixel(p);
    let z = glow_depth(&Projection::new(camera.near, camera.far), (p - camera.eye).dot(camera.forward));
    let drawn = camera.drawn(p);
    let (a, b) = billboard_axes(glow_angle(drawn.x, camera.viewport), camera.right, camera.up);
    let corners = billboard(drawn, camera.drawn(p + a * kind.size), camera.drawn(p + b * kind.size));
    let rgb = gs_rgb(Vec3::from_array(halo.colour).normalize_or_zero().to_array());
    let sprite = Sprite { corners, uv: [Vec2::ZERO, Vec2::ONE], rgb, alpha: [1.0, 1.0], texture: kind.texture };
    if z > GLOW_NEAR {
        Some(GlowDraw { sprite, test: Some(DepthTest::glow(at, z, camera.viewport)), point: p - camera.forward * kind.test })
    } else {
        Some(GlowDraw { sprite, test: None, point: p })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(values: [f32; 9], texture: i32, rate: f32) -> Record {
        let mut data = rate.to_le_bytes().to_vec();
        for (i, v) in values.iter().enumerate() {
            data.extend_from_slice(&if i == 6 { texture.to_le_bytes() } else { v.to_le_bytes() });
        }
        Record { kind: 9, data: Some(data) }
    }

    fn painter(r: Record) -> Painter {
        let tree = painter::QuadTree { scale: 1.0, origin: [0.0, 0.0], root: 0, outside: -1, nodes: vec![[0, 0, 0, 0]] };
        let mut layers = vec![None; 14];
        layers[painter::setting::SUN] = Some(painter::Layer { tree, records: vec![r] });
        Painter { version: 0x10, layers }
    }

    #[test]
    fn the_default_sun_stands_at_107_and_16_degrees() {
        let d = Sun::default().direction();
        let (az, el) = (107.0f32.to_radians(), 16.0f32.to_radians());
        assert!((d - Vec3::new(az.cos() * el.cos(), az.sin() * el.cos(), el.sin())).length() < 1e-5);
        assert_eq!(Sun::default().half_size(), 320.0);
    }

    #[test]
    fn a_query_snaps_then_blends_and_the_texture_only_snaps() {
        // Location 1's sun at rate −0.1.
        let p = painter(record([10.57, 124.9, 0.9, 0.9, 0.9, 0.9, 0.0, 0.91, 284.7], 0, -0.1));
        let mut q = SunQuery::default();
        let s = q.at(Some(&p), 0.0, 0.0);
        assert_eq!((s.elevation, s.azimuth, s.size, s.texture), (10.57, 124.9, 284.7, 0));
        let d = s.direction();
        assert!((d.z - 10.57f32.to_radians().sin()).abs() < 1e-6 && d.x < 0.0 && d.y > 0.0);
        // Off the map: the defaults; then a blend by 0.01 toward a record
        // with no sun leaves the texture at 0.
        assert_eq!(q.at(None, 0.0, 0.0), Sun::default());
        let p = painter(record([10.0, 20.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 100.0], -1, -0.1));
        let s = q.at(Some(&p), 0.0, 0.0);
        assert_eq!(s.texture, 0);
        assert!((s.size - (0.01 * 100.0 + 0.99)).abs() < 1e-5);
        // A restart snaps.
        q.restart();
        assert_eq!(q.at(Some(&p), 0.0, 0.0).texture, -1);
    }

    #[test]
    fn the_read_back_counts_the_test_rectangle_and_halves_at_the_edge() {
        let t = DepthTest::sun(Vec2::new(100.0, 100.0), VIEWPORT);
        assert_eq!(t.test, [92.0, 92.0, 16.0, 16.0]);
        assert_eq!(t.read, t.test);
        assert_eq!(t.visibility(|_, _| true), 1.0);
        assert_eq!(t.visibility(|x, _| x < 100), 0.5);
        // Cut by the left edge: 12 of 16 columns on screen, read from 0.
        let t = DepthTest::sun(Vec2::new(4.0, 100.0), VIEWPORT);
        assert_eq!(t.read, [0.0, 92.0, 16.0, 16.0]);
        assert_eq!(t.visibility(|_, _| true), (192.0 - 128.0) / 128.0);
        // At the right: held 16 inside.
        assert_eq!(DepthTest::sun(Vec2::new(510.0, 600.0), VIEWPORT).read, [496.0, 496.0, 16.0, 16.0]);
    }

    #[test]
    fn a_near_glow_tests_a_rectangle_growing_with_depth() {
        let t = DepthTest::glow(Vec2::new(200.0, 300.0), 0.006, VIEWPORT);
        assert_eq!(t.test, [198.0, 299.0, 4.0, 2.0]);
        assert_eq!(t.read, [192.0, 296.0, 16.0, 8.0]);
        let t = DepthTest::glow(Vec2::new(200.0, 300.0), 0.5, VIEWPORT);
        assert_eq!(t.test, [192.0, 296.0, 16.0, 8.0]);
        // About 50 m on the game's planes.
        let p = Projection::new(30.0, 30000.0);
        assert!(glow_depth(&p, 4900.0) > GLOW_NEAR && glow_depth(&p, 5100.0) < GLOW_NEAR);
    }

    #[test]
    fn flares_line_up_through_the_centre() {
        let camera = Camera { eye: Vec3::ZERO, right: Vec3::X, up: Vec3::Z, forward: Vec3::Y, near: 30.0, far: 30000.0, to_clip: |p: Vec3| Vec4::new(p.x, p.z, 30.0, p.y), viewport: VIEWPORT, whole_pixels: true };
        // Straight ahead: everything at the centre.
        let s = Sun { elevation: 0.0, azimuth: 90.0, ..Sun::default() };
        let d = sun(&s, 0.85, &camera).unwrap();
        assert_eq!(d.sprites.len(), 10);
        let at = (d.sprites[0].corners[0] + d.sprites[0].corners[3]) * 0.5;
        assert!((at - Vec2::splat(256.0)).abs().max_element() <= 1.0);
        assert_eq!(d.sprites[0].corners[0], at - 320.0);
        assert_eq!(d.sprites[0].texture, "sun1");
        assert_eq!((d.sprites[5].corners[0] + d.sprites[5].corners[3]) * 0.5, Vec2::splat(256.0));
        assert_eq!(d.sprites[3].alpha, [0.224269, 0.85]);
        assert_eq!(d.sprites[3].rgb, [120, 69, 0]);
        assert_eq!(d.sprites[3].uv, [Vec2::ZERO, Vec2::splat(0.5)]);
        // Off to the right: the first flare 1.3 of the way.
        let s = Sun { elevation: 0.0, azimuth: 80.0, ..Sun::default() };
        let d = sun(&s, 1.0, &camera).unwrap();
        let x = (d.sprites[0].corners[0].x + d.sprites[0].corners[3].x) * 0.5;
        let f = (d.sprites[1].corners[0].x + d.sprites[1].corners[3].x) * 0.5;
        assert_eq!(f, 256.0 + (x - 256.0) * 1.3);
        // No intensity: neither the sun nor its flares.
        let s = Sun { elevation: 0.0, azimuth: 90.0, intensity: 0.0, ..Sun::default() };
        assert!(sun(&s, 1.0, &camera).unwrap().sprites.is_empty());
        // Behind: none; no sun for texture −1.
        assert!(sun(&Sun { azimuth: 270.0, ..Sun::default() }, 1.0, &camera).is_none());
        assert!(sun(&Sun { texture: -1, azimuth: 90.0, ..Sun::default() }, 1.0, &camera).is_none());
    }

    #[test]
    fn a_glow_turns_with_its_screen_x_and_reads_back_when_near() {
        assert_eq!(glow_angle(0.0, VIEWPORT), -1.5707964);
        assert_eq!(glow_angle(256.0, VIEWPORT), 0.0);
        let (a, b) = billboard_axes(0.0, Vec3::X, Vec3::Z);
        assert_eq!((a, b), (Vec3::X, Vec3::Z));
        assert_eq!(billboard(Vec2::new(10.0, 10.0), Vec2::new(12.0, 10.0), Vec2::new(10.0, 7.0)), [
            Vec2::new(8.0, 13.0),
            Vec2::new(12.0, 13.0),
            Vec2::new(8.0, 7.0),
            Vec2::new(12.0, 7.0)
        ]);
        let camera = Camera { eye: Vec3::ZERO, right: Vec3::X, up: Vec3::Z, forward: Vec3::Y, near: 30.0, far: 30000.0, to_clip: |p: Vec3| Vec4::new(p.x, p.z, 30.0, p.y), viewport: VIEWPORT, whole_pixels: true };
        let near = Halo { flags: 0x10, colour: [0.0, 0.0, 2.0], position: [0.0, 1000.0, 0.0] };
        let g = glow(&near, &camera).unwrap();
        assert_eq!((g.sprite.texture, g.sprite.rgb), ("shal", [0, 0, 128]));
        assert_eq!(g.point, Vec3::new(0.0, 900.0, 0.0));
        assert!(g.test.is_some());
        let far = Halo { flags: 0x20, colour: [1.0, 0.0, 0.0], position: [0.0, 10000.0, 0.0] };
        let g = glow(&far, &camera).unwrap();
        assert_eq!((g.sprite.texture, g.test, g.point), ("mhal", None, Vec3::new(0.0, 10000.0, 0.0)));
        assert!(glow(&Halo { flags: 0x30, ..far }, &camera).is_none());
    }

    #[test]
    fn a_glow_off_whole_pixels_keeps_its_side_as_it_moves() {
        let side = |x: f32, whole_pixels: bool| {
            let camera = Camera { eye: Vec3::ZERO, right: Vec3::X, up: Vec3::Z, forward: Vec3::Y, near: 30.0, far: 30000.0, to_clip: |p: Vec3| Vec4::new(p.x, p.z, 30.0, p.y), viewport: VIEWPORT, whole_pixels };
            let g = glow(&Halo { flags: 0x20, colour: [1.0; 3], position: [x, 1000.0, 3.3] }, &camera).unwrap();
            let c = g.sprite.corners;
            ((c[1] - c[0]).length(), g.test.unwrap().test)
        };
        // Truncated, the side steps as the glow moves by fractions of a
        // pixel; unrounded it doesn't, and the test is the same.
        let sides: Vec<_> = (0..8).map(|k| side(1.0 + k as f32 * 0.37, true).0).collect();
        assert!(sides.iter().any(|&s| s != sides[0]));
        for k in 0..8 {
            let x = 1.0 + k as f32 * 0.37;
            assert!((side(x, false).0 - side(1.0, false).0).abs() < 0.05);
            assert_eq!(side(x, false).1, side(x, true).1);
        }
    }

    #[test]
    fn colours_pack_as_the_renderer_packs_them() {
        assert_eq!(gs_rgb([0.9, 0.9, 0.9]), [115, 115, 115]);
        assert_eq!(gs_rgb([1.0, 0.5, 0.0]), [128, 64, 0]);
        // 2.0 carries into the next byte, as the OR does.
        assert_eq!(gs_rgb([2.0, 0.0, 0.0]), [0, 1, 0]);
    }
}
