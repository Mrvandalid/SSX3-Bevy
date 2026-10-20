//! The board's wake (`cBoardWakeFX`, the rider machine's `+0x3B0`;
//! `docs/code/effects.md`, *The board's wake*): a fan of lines thrown off
//! the board's edge while it carves, laid as a ring of segments that drift
//! with the board's velocity and spread along their fan, the outer lines
//! falling, and drawn as strips between neighbouring lines with `wake`.

use crate::ribbon::{Blend, Bones, Draw, Strip, Vertex, channel, noise_fractal};
use glam::Vec3;

/// The most lines and segments (a player's).
const LINES: usize = 5;
const SEGMENTS: usize = 32;
/// A tick (gp−0x3C3C).
const TICK: f32 = 0.016_666_668;

/// The surface records' words the wake reads (`C+0x438` indexes them):
/// word 18 the wake's strength (none below 0.05), word 19 its width scale,
/// word 33 whether it throws spray. From the game's memory in a Snow Jam
/// race (PAL 1.0; `reference/ram`), as `ssx3_rider::surface::SURFACES`.
pub const SURFACE: [(f32, f32, bool); 19] = [
    (1.0, 0.5, false),
    (1.0, 0.78, false),
    (1.0, 1.0, true),
    (1.0, 1.05, true),
    (0.0, 0.0, false),
    (0.0, 0.5, false),
    (0.75, 0.4, false),
    (0.0, 1.0, false),
    (0.0, 0.0, false),
    (0.0, 0.0, false),
    (0.0, 0.0, false),
    (0.0, 0.0, false),
    (0.0, 0.0, false),
    (1.0, 1.05, true),
    (0.0, 1.0, false),
    (0.0, 1.0, false),
    (0.0, 1.0, false),
    (0.0, 1.0, false),
    (0.0, 1.0, false),
];

/// What the wake reads of its rider each tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Input {
    /// Physics mode 0 (`rider_physics_mode`).
    pub ground: bool,
    /// The velocity (`C+0x1E0`, cm/s) and the ground normal (`+0x370`).
    pub velocity: Vec3,
    pub normal: Vec3,
    /// The lean (`+0x1F0`), the brake (`+0x214`), the pitch (`+0x208`) and
    /// the press's hold (`+0x274`, 0–1).
    pub lean: f32,
    pub brake: f32,
    pub pitch: f32,
    pub hold: f32,
    /// The stance flag (`+0x320`).
    pub stance: bool,
    /// The surface type (`+0x438`).
    pub surface: u16,
    /// The board's side in the ground's plane (`+0x3B0`).
    pub ground_side: Vec3,
    pub bones: Bones,
    /// The rider's view record's ground colour (`+0x28`: A, R, G, B).
    pub colour: [f32; 4],
}

/// A segment (0x70 bytes, `WakeLines_cBoardWakeFX`): each line's fan
/// vector, the first line's velocity, the spray and the age.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Segment {
    fans: [Vec3; LINES],
    velocity: Vec3,
    spray: f32,
    age: f32,
}

/// The wake (`fx_wake_init`, `fx_wake_reset`).
#[derive(Debug, Clone, PartialEq)]
pub struct Wake {
    /// Lines, segments in the ring and a segment's life (s).
    lines: usize,
    ring: usize,
    life: f32,
    /// The newest segment and how many live (`+0x08`, `+0x04`).
    head: usize,
    count: usize,
    segments: [Segment; SEGMENTS],
    /// Each line's vertices, one a segment (`WakeVerts_cBoardWakeFX`).
    verts: [[Vertex; SEGMENTS]; LINES],
    /// What each line's fan gains along Z a tick (`+0x24`): the outer lines fall.
    fall: [f32; LINES],
    /// The noise's phase (`+0x38`), running (`+0x3C`), segments laid (`+0x40`).
    phase: f32,
    running: bool,
    laid: i32,
    /// Where the last segment was laid (`+0x50`), and the eased frame: the
    /// ground normal (`+0x60`), the carve's side (`+0x70`), the board's X (`+0x80`).
    last: Vec3,
    normal: Vec3,
    side: Vec3,
    forward: Vec3,
    /// The eased intensity (`+0x90`) and width (`+0x94`, the alpha).
    intensity: f32,
    width: f32,
    /// The ground colour × 2, held to 0–1 (`+0xA0`: A, R, G, B).
    colour: [f32; 4],
    /// The side it started carving on (`+0xB0`: the lean below 0).
    left: bool,
}

impl Wake {
    /// A reset wake (`fx_wake_reset`): a player (`C+0x870` ≥ 0) gets 5
    /// lines, 32 segments and a life of 1.25 s, an AI rider 4, 22 and 0.8.
    pub fn new(player: bool) -> Self {
        let (lines, ring, life) = if player { (5, 32, 1.25) } else { (4, 22, 0.8) };
        let mut verts = [[Vertex::default(); SEGMENTS]; LINES];
        let mut fall = [0.0; LINES];
        for (i, line) in verts.iter_mut().enumerate() {
            let v = 0.99 - i as f32 * (0.98 / (lines - 1) as f32);
            for p in line.iter_mut() {
                p.st = [0.0, v];
            }
            fall[i] = (i as f32 / (lines - 1) as f32) * -25.000_002;
        }
        Wake {
            lines,
            ring,
            life,
            head: 0,
            count: 0,
            segments: [Segment::default(); SEGMENTS],
            verts,
            fall,
            phase: 0.0,
            running: false,
            laid: 0,
            last: Vec3::ZERO,
            normal: Vec3::ZERO,
            side: Vec3::ZERO,
            forward: Vec3::ZERO,
            intensity: 0.0,
            width: 0.0,
            colour: [1.0; 4],
            left: false,
        }
    }

    /// Live segments.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The newest segment's outer line's fan vector (cm/s), while any
    /// segment lives (`+0x04` ≥ 1): what the snow spray's carve follows on
    /// the surfaces with word 30 (`fx_spray_carve` reads the segment at the
    /// head `+0x08` of the ring `+0x0C`, its line `+0xB4` − 1). Its w, 0 in
    /// the game's memory, is left out.
    pub fn newest_outer_fan(&self) -> Option<Vec3> {
        (self.count >= 1).then(|| self.segments[self.head].fans[self.lines - 1])
    }

    /// `fx_wake_step` (`0x2DCDE0`, riders' tick phase 11).
    pub fn step(&mut self, input: &Input) {
        self.age();
        let (strength, scale, sprays) = SURFACE.get(usize::from(input.surface)).copied().unwrap_or(SURFACE[0]);
        let n = input.normal;
        let stance = if input.stance { -1.0 } else { 1.0 };
        let b = &input.bones;
        // The second table's X (× the model's scale), turned with the stance.
        let x2 = b.board_x * b.scale * stance;
        let lean = -input.lean;
        let e = lean.abs() * (1.0 - input.brake.abs());
        // The carve's side: X × n, turned to the lean's side.
        let side = x2.cross(n) * if lean < 0.0 { -1.0 } else { 1.0 };
        let speed = input.velocity.length().min(1_666.666_7);
        // The emit point: the board bone, along its X by the pitch, along
        // its Z to the lean's side.
        let z_sign = if lean < 0.0 { -1.0 } else { 1.0 };
        let p = b.board + b.board_x * ((input.pitch.abs() * 118.0 - 40.0) * stance) + b.board_z * 15.0 * z_sign * stance;
        let dir = input.velocity.try_normalize().unwrap_or(Vec3::ZERO);
        let a = (input.ground_side.dot(dir).abs() * 0.8 + e * 0.5).min(1.0);
        let mut w = (a + a).clamp(0.0, 0.25);
        if speed > 555.555_54 {
            w += ((a - 0.25) * 2.7).clamp(0.0, 0.35);
        }
        let spray = if sprays && speed > 1_111.111_1 { ((a - 0.54) * 35.0).clamp(0.0, 4.5) } else { 0.0 };
        let mut intensity = speed * w * scale;
        let emitting = input.ground && input.hold.abs() <= 0.15 && intensity >= 416.666_7 && e >= 0.15 && strength >= 0.05;
        if !emitting {
            intensity = 0.0;
        }
        if !self.running {
            if !emitting {
                return;
            }
            // Starting: the frame as it is, two segments, the first clear.
            self.intensity = 0.0;
            self.forward = x2;
            self.side = side;
            self.normal = n;
            self.last = p;
            self.laid = 0;
            self.left = lean > 0.0;
            self.width = 0.0;
            self.add_segment(input.colour);
            self.set_head(0.0, p, input);
            self.width = strength;
            self.add_segment(input.colour);
            self.set_head(0.0, p, input);
            self.running = true;
            return;
        }
        // Switching sides drops the intensity.
        if (self.left && lean < 0.0) || (!self.left && lean > 0.0) {
            intensity = 0.0;
            self.intensity = 0.0;
        }
        if input.ground {
            self.normal = self.normal * 0.8 + n * 0.199_999_99;
            self.side = self.side * 0.8 + side * 0.199_999_99;
            self.forward = self.forward * 0.8 + x2 * 0.199_999_99;
            self.width = self.width * 0.7 + strength * 0.3;
            self.intensity = self.intensity * 0.8 + intensity * 0.199_999_99;
            if self.width > 0.05 && self.intensity > 55.555_557 {
                if (p - self.last).length() > 50.0 {
                    self.add_segment(input.colour);
                    self.last = p;
                }
                self.set_head(spray, p, input);
                return;
            }
        }
        self.width = 0.0;
        self.running = false;
        self.set_head(0.0, p, input);
    }

    /// Every live segment ages a tick; those past the life drop off the
    /// tail. The first line drifts with the segment's velocity, slowing to
    /// rest at 0.3 s; the others drift with it and spread along their fans
    /// (faster while the spray lasts, the first 0.05 s), the fans falling.
    fn age(&mut self) {
        let mut k = 0;
        while k < self.count {
            let idx = (self.head + k) % self.ring;
            let seg = &mut self.segments[idx];
            seg.age += TICK;
            if self.life < seg.age {
                self.count = k;
                break;
            }
            let drift = seg.velocity * (1.0 - seg.age * 3.333_333_3).max(0.0) * TICK;
            self.verts[0][idx].pos += drift;
            let spread = ((1.0 - (seg.age * 20.0).min(1.0)) * seg.spray + 1.0) * TICK;
            for i in 1..self.lines {
                self.verts[i][idx].pos += seg.fans[i] * spread + drift;
                seg.fans[i].z += self.fall[i];
            }
            k += 1;
        }
    }

    /// `fx_wake_add_segment` (`0x2DDD80`): a new head with the ground
    /// colour × 2 (held to 0–1, × 128 into each line's vertex) and u half
    /// the segments laid, wrapped into ±32.
    fn add_segment(&mut self, colour: [f32; 4]) {
        self.phase += 0.033_333_335;
        if self.phase >= 4.0 {
            self.phase -= 4.0;
        }
        if self.count < self.ring {
            self.count += 1;
        }
        self.head = (self.head + self.ring - 1) % self.ring;
        self.colour = colour.map(|c| (c + c).clamp(0.0, 1.0));
        let mut u = self.laid as f32 * 0.5;
        u -= (u * 0.015_625) as i32 as f32 * 64.0 + 32.0;
        let rgb = [channel(self.colour[1], 128.0), channel(self.colour[2], 128.0), channel(self.colour[3], 128.0)];
        for line in self.verts.iter_mut() {
            let v = &mut line[self.head];
            v.st[0] = u;
            v.rgba[..3].copy_from_slice(&rgb);
        }
        self.laid += 1;
    }

    /// `fx_wake_set_head` (`0x2DDA58`): the head segment's fan (from the
    /// eased frame, the intensity and the noise), its velocity, its spray
    /// and every line's vertex 5 cm under the emit point, the width as alpha.
    fn set_head(&mut self, spray: f32, p: Vec3, input: &Input) {
        let noise = noise_fractal(self.phase, 3);
        let seg = &mut self.segments[self.head];
        seg.age = 0.0;
        let speed = input.velocity.length();
        seg.velocity = ((self.forward * -1.0) * speed - input.velocity * -1.0) * 0.85;
        let gain = self.intensity * (noise * 0.25 + 1.0);
        for i in 0..self.lines {
            let mut t = i as f32 / (self.lines - 1) as f32;
            let t2 = t * t;
            if i == self.lines - 1 {
                t *= 0.9;
            }
            seg.fans[i] = (self.side * t2 * 0.75 + self.normal * t) * gain;
        }
        seg.spray = spray;
        let at = p - input.normal * 5.0;
        let alpha = channel(self.width, 128.0);
        for line in self.verts.iter_mut().take(self.lines) {
            line[self.head].pos = at;
            line[self.head].rgba[3] = alpha;
        }
    }

    /// `fx_wake_draw` (`0x2DD7E0`) through the renderer's line-pair strips
    /// (`gfx` vtable `+0x2D4`, `0x387F08`, `0x388130`): one strip between
    /// each pair of neighbouring lines over the live segments from the head
    /// (at most the ring less two), texture 56 `wake` repeated, blended
    /// (Cs − Cd) × As + Cd on layer 7; the kind-3 program's pair routine
    /// (1857) scales each pair's alpha by clamp(1.25 + k × step, 0, 1),
    /// stepping to the fade of the oldest segment (its life left, × 1.25
    /// from 0.8 down) at the tail.
    pub fn draw(&self) -> Option<Draw> {
        if self.count == 0 {
            return None;
        }
        let drawn = self.count.min(self.ring - 2);
        if drawn <= 1 {
            return None;
        }
        let oldest = self.segments[(self.head + self.count - 1) % self.ring].age;
        let fade = (self.life - oldest) / self.life;
        let end = if fade <= 0.8 { fade * 1.25 } else { 1.0 };
        let step = (end - 1.25) / self.count as f32;
        let strips = (0..self.lines - 1)
            .map(|i| {
                (0..drawn)
                    .map(|k| {
                        let idx = (self.head + k) % self.ring;
                        let f = (1.25 + k as f32 * step).clamp(0.0, 1.0);
                        let faded = |mut v: Vertex| {
                            v.rgba[3] = (f32::from(v.rgba[3]) * f) as u8;
                            v
                        };
                        [faded(self.verts[i][idx]), faded(self.verts[i + 1][idx])]
                    })
                    .collect::<Strip>()
            })
            .collect();
        Some(Draw { texture: 56, clamp: false, blend: Blend::Alpha, gequal: false, layer: 7, strips })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Carving hard right across a snow slope at 15 m/s.
    fn carving() -> Input {
        Input {
            ground: true,
            velocity: Vec3::new(1500.0, 0.0, 0.0),
            normal: Vec3::Z,
            lean: -1.0,
            brake: 0.0,
            pitch: 0.0,
            hold: 0.0,
            stance: false,
            surface: 0,
            ground_side: Vec3::new(0.0, 1.0, 0.0),
            bones: Bones { board: Vec3::new(0.0, 0.0, 10.0), board_x: Vec3::X, board_z: Vec3::Y, scale: 1.0, ..Default::default() },
            colour: [1.0, 0.5, 0.5, 0.5],
        }
    }

    #[test]
    fn sizes_by_player() {
        let (p, ai) = (Wake::new(true), Wake::new(false));
        assert_eq!((p.lines, p.ring, p.life), (5, 32, 1.25));
        assert_eq!((ai.lines, ai.ring, ai.life), (4, 22, 0.8));
        assert_eq!(p.verts[0][0].st[1], 0.99);
        assert!((p.verts[4][0].st[1] - 0.01).abs() < 1e-6);
        assert_eq!(p.fall[4], -25.000_002);
    }

    #[test]
    fn a_carve_starts_with_two_segments_and_lays_one_each_50_cm() {
        let mut w = Wake::new(true);
        let mut input = carving();
        w.step(&input);
        assert!(w.running);
        assert_eq!(w.count, 2);
        // The first segment is clear, the head as strong as the surface.
        assert_eq!(w.verts[0][w.head].rgba[3], 128);
        assert_eq!(w.verts[0][(w.head + 1) % w.ring].rgba[3], 0);
        // The ground colour × 2 into the vertices as the GS's 1.0.
        assert_eq!(&w.verts[2][w.head].rgba[..3], &[128, 128, 128]);
        for _ in 0..6 {
            input.bones.board += input.velocity / 60.0;
            w.step(&input);
        }
        // 25 cm a tick: a segment every third tick (past 50 cm).
        assert_eq!(w.count, 4);
        // The head sits 5 cm under the emit point.
        let p = input.bones.board + Vec3::X * -40.0 + Vec3::Y * 15.0;
        assert!((w.verts[0][w.head].pos - (p - Vec3::Z * 5.0)).length() < 1e-3);
    }

    #[test]
    fn no_wake_without_a_carve_or_off_the_snow() {
        let mut w = Wake::new(true);
        let mut input = carving();
        input.lean = 0.1;
        w.step(&input);
        assert!(!w.running);
        let mut input = carving();
        input.surface = 4;
        w.step(&input);
        assert!(!w.running);
        let mut input = carving();
        input.ground = false;
        w.step(&input);
        assert!(!w.running && w.draw().is_none());
    }

    #[test]
    fn the_segments_age_off_and_the_strips_fade() {
        let mut w = Wake::new(false);
        let mut input = carving();
        for _ in 0..30 {
            input.bones.board += input.velocity / 60.0;
            w.step(&input);
        }
        let d = w.draw().expect("a wake");
        assert_eq!(d.strips.len(), 3);
        assert!(d.strips.iter().all(|s| s.len() == w.count.min(20)));
        // Lifting off stops it; the rest age away within the life.
        input.ground = false;
        w.step(&input);
        assert!(!w.running);
        for _ in 0..50 {
            w.step(&input);
        }
        assert_eq!(w.count, 0);
        assert!(w.draw().is_none());
    }

    #[test]
    fn the_spray_reads_the_newest_outer_fan_while_a_segment_lives() {
        let mut w = Wake::new(false);
        assert_eq!(w.newest_outer_fan(), None);
        let mut input = carving();
        for _ in 0..10 {
            input.bones.board += input.velocity / 60.0;
            w.step(&input);
        }
        let fan = w.newest_outer_fan().expect("a wake");
        assert_eq!(fan, w.segments[w.head].fans[3]);
        // Out to the carve's side and up the normal.
        assert!(fan.z > 0.0 && fan.y.abs() > 0.0, "{fan}");
        // Stopped, the head's fan falls with its age until it drops off.
        input.ground = false;
        w.step(&input);
        let stopped = w.newest_outer_fan().expect("still live");
        w.step(&input);
        assert!(w.newest_outer_fan().expect("still live").z < stopped.z);
        for _ in 0..60 {
            w.step(&input);
        }
        assert_eq!(w.newest_outer_fan(), None);
    }

    #[test]
    fn the_outer_lines_spread_and_fall() {
        let mut w = Wake::new(true);
        let mut input = carving();
        for _ in 0..20 {
            input.bones.board += input.velocity / 60.0;
            w.step(&input);
        }
        let tail = (w.head + w.count - 1) % w.ring;
        let (inner, outer) = (w.verts[0][tail].pos, w.verts[4][tail].pos);
        assert!((outer - inner).length() > 1.0, "{inner} {outer}");
        assert!(w.segments[tail].fans[4].z < w.segments[w.head].fans[4].z);
    }
}
