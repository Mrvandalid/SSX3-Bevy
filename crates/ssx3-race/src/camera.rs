//! The camera (`docs/code/camera.md`): the chase controller's stack of
//! camera algorithms ([`Camera`]), blended by weight: the chase algorithms
//! (DEFAULT_2/3/4, the Near, Mid and Far cameras; Mid, id 0x3D, is what a
//! race starts with) and SPOKE (0x42, for handplants and a few course
//! triggers), each run once a tick on a target, the rider's hips; then the
//! camera object keeps the camera clear of the ground (`0x15EE70`). The
//! course's camera triggers ([`Triggers`]) switch algorithms in places.
//! Game space throughout: cm, Z up.

use glam::{Mat3, Vec3};
use ssx3_formats::world::{camtrig, painter};

use crate::rand::Rand;
use ssx3_rider::collide::{CollisionWorld, Hit, PatchCache};

/// How the rider moves (its physics mode, `rider_physics_mode`), as the
/// camera reads it: the board's ([`ssx3_rider::board::Mode`]).
pub use ssx3_rider::board::Mode;


/// What the camera reads of its target (`RiderCameraTarget`, vtable
/// `0x45B3C8`): the hips bone's position (`0x11FF48`), the root (the
/// movement object's position), the velocity, the forward (`Rider+0x1B0`),
/// the previous ground normal (`+0x380`), the physics mode, the boost
/// (`+0x2FC`), the crouch (`+0x220`), the surface (`+0x438`), in a
/// stall's arc the spot's tangent (`machine+0x130`), the landing predicted
/// (its air time, `+0x64`, `+0x9C`) and its angle (`0x15F7F0`), and the last
/// ollie's kick (`+0x5A4`) and launch direction (`+0x3C0`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Target {
    pub hips: Vec3,
    pub root: Vec3,
    pub vel: Vec3,
    pub forward: Vec3,
    pub prev_normal: Vec3,
    pub mode: Mode,
    pub boost: f32,
    pub crouch: f32,
    pub surface: u16,
    /// The ground's world section (`Rider+0x434`, [`ssx3_rider::board::Ground::section`]).
    pub section: u8,
    pub tangent: Vec3,
    pub landing: Option<f32>,
    /// The predictor's time (`+0x64`): the landing's once found, else how
    /// far its search has got.
    pub flight_time: f32,
    /// The angle between the landing's normal and the way the rider comes
    /// in (0 straight into it, π/2 grazing).
    pub landing_angle: f32,
    pub kick: f32,
    pub launch: Vec3,
    /// The player's chase manual camera inputs through its input map
    /// (`ChaseManualCamHeading`, `ChaseManualCamPitch`,
    /// `ChaseManualCamStrafe`: codes 0xBE–0xC0, the left stick's x and y and
    /// the right stick's x), which the Manual camera reads.
    pub sticks: [f32; 3],
}

/// The renderer's vertical field of view (full angle, rad) for the
/// camera's `fov`. The projection (`0x376798`) scales by
/// (width / 2) / tan(fov), so `fov` is the horizontal half-angle, and by
/// 4/3 more vertically for the 4:3 picture: the vertical half-angle is
/// atan(0.75 tan(fov)). Mid's 0.754 is 86° across, 70° high.
pub fn vertical_fov(fov: f32) -> f32 {
    2.0 * (0.75 * fov.tan()).atan()
}

/// The yaw and pitch of a view along `d` (`cam_algo_yaw_pitch`, `0x1666B0`):
/// the pitch −atan(dz / the horizontal length), positive looking down; the
/// yaw the horizontal direction's angle from +X, 0 to 2π (2π less it when
/// its y isn't positive; 0 with no horizontal length, and its angle taken
/// as 0 under 0.001).
fn yaw_pitch(d: Vec3) -> (f32, f32) {
    let h = Vec3::new(d.x, d.y, 0.0);
    let len = h.length();
    let pitch = -ssx3_rider::fpu::atan(ssx3_rider::fpu::div(d.z, len));
    if len > 0.0 {
        let angle = if len < 0.001 { 0.0 } else { std::f32::consts::FRAC_PI_2 - (h.x / len).clamp(-1.0, 1.0).asin() };
        (if h.y > 0.0 { angle } else { std::f32::consts::TAU - angle }, pitch)
    } else {
        (0.0, pitch)
    }
}

/// The view direction for a yaw and pitch (`cam_dir_from_angles`,
/// `0x166928`): +X turned down by the pitch about Y, then by the yaw about Z.
fn dir_from_angles(yaw: f32, pitch: f32) -> Vec3 {
    let (sp, cp) = pitch.sin_cos();
    let (sy, cy) = yaw.sin_cos();
    Vec3::new(cp * cy, cp * sy, -sp)
}

/// The pitch lag's numbers (each algorithm's slot `+0x38`: DEFAULT_2, 3
/// and 4 at `0x176B50`, `0x176E50`, `0x177150`, SPOKE at `0x177F38`, all the
/// same): tilting up (or level) the weight kept of last tick's pitch and the
/// most it may trail (°), then tilting down.
const LAG_UP: (f32, f32) = (0.926_426_3, 16.140_757);
const LAG_DOWN: (f32, f32) = (0.842_568_76, 6.654_887_7);
/// Degrees to radians, as the lag has it (`gp−0x68B8`: a bit over π/180).
const DEG: f32 = 0.017_453_294;

/// The pitch lag (`cam_pitch_lag`, `0x166310`), on an algorithm's camera
/// `eye` and look-at `look` with its pitch kept from last tick (`+0x1D8`):
/// the pitch toward the look-at p is drawn from the kept one s, k s +
/// (1 − k) p, with k and a limit by which way it tilts ([`LAG_UP`],
/// [`LAG_DOWN`]); when that view trails the true one by more than the
/// limit, k is scaled down by limit / the angle. The kept pitch becomes the
/// result, and the look-at moves onto the new view line at the hips' depth
/// (the hips projected onto it), which is how the lag outlives the camera
/// object rebuilding its orientation from the eye and the look-at.
fn pitch_lag(kept: &mut f32, eye: Vec3, look: &mut Vec3, hips: Vec3) {
    let to = *look - eye;
    let (yaw, p) = yaw_pitch(to);
    let s = *kept;
    let (mut k, limit) = if s < p { LAG_DOWN } else { LAG_UP };
    let view = dir_from_angles(yaw, k * s + (1.0 - k) * p);
    let m = (to.length_squared() * view.length_squared()).sqrt();
    let angle = if m < 0.001 { 0.0 } else { std::f32::consts::FRAC_PI_2 - (to.dot(view) / m).clamp(-1.0, 1.0).asin() };
    if limit * DEG < angle {
        k /= angle / (limit * DEG);
    }
    *kept = k * s + (1.0 - k) * p;
    let d = dir_from_angles(yaw, *kept);
    *look = eye + d * ((hips - eye).dot(d) / d.dot(d));
}

/// What every algorithm here asks for besides its field of view (the root
/// class, `cam_algo_base_new`, `0x162320`: near 10 cm, far 300 m); the
/// camera object holds them to its set-up ([`Planes`]).
const ALGO_NEAR: f32 = 10.0;
const ALGO_FAR: f32 = 30_000.0;

/// A camera object's planes as set up (`cam_list_players_new`, `0x22E3A8`,
/// through the view's `cam_view_setup`, `0x15D770`): the field of view (the
/// horizontal half-angle) and the near and far planes (cm), which also
/// bound what the algorithms ask for.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Planes {
    pub fov: f32,
    pub near: f32,
    pub far: f32,
}

/// One player's: π/4, 30 cm and 300 m (`gp−0x51CC`, `gp−0x51D4`).
pub const ONE_PLAYER: Planes = Planes { fov: std::f32::consts::FRAC_PI_4, near: 30.0, far: 30_000.0 };
/// Split screen's: the far plane at 200 m (`gp−0x51D0`).
pub const TWO_PLAYERS: Planes = Planes { far: 20_000.0, ..ONE_PLAYER };

/// The location whose WorldPainter every query asks (gp+0x788, read by
/// `wp_query_at`, `0x2C04A0`): the camera's far plane and fog, the riders'
/// and instances' light sets, the sparkles, the music zones. Only the
/// effects' step for view 0 sets it (`fx_view_step`, `0x2ED1B8`, the
/// riders' tick phase 9), each tick: first, while a NIS plays (gp+0xA84,
/// set by `nis_play` `0x278C90` and cleared by `nis_stop` `0x27BCB8` and the
/// script engine's teardown `0x2782B8`, through `0x2EF090`), the location of
/// the loaded event's own section (the section manager's `+0x1BC`, its
/// record `0x442098` + 0x28 × event, word 0; that section's id
/// `0x441D6C` + 16 × section, `0x22E088`) when the world has it active (its
/// location record's `+0x24` is 6) and it isn't the one last written
/// (gp+0xA94, −1 at boot, written with gp+0x788 each time, so the test
/// never changes what is kept); then, when the rider's ground instance is a
/// terrain patch (`Rider+0x430` not −1: `ground_probe`, `air_touchdown`
/// and `tumble_probe` write −1 for anything else, and the rails leave it),
/// the patch's location (the id's low byte), which so wins over the NIS's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PainterLocation {
    /// gp+0x788 (0 at boot).
    pub location: u8,
}

impl PainterLocation {
    /// `fx_view_step`'s update for view 0: `nis` the event's location while
    /// a NIS plays and the world has it active, `ground` the location of
    /// the terrain patch the rider's ground instance is (none on anything
    /// else).
    pub fn step(&mut self, nis: Option<u8>, ground: Option<u8>) {
        if let Some(l) = ground.or(nis) {
            self.location = l;
        }
    }
}

/// The WorldPainter's camera setting (type 4) as the camera object queries
/// it, each tick at its eye's (x, y) (`fx_view_step`, `0x2ED1B8`, on the
/// camera's own slot, then `0x2EE0E0` reads it): a `WorldPainterQuery`
/// (`wp_query_at`, `0x2C04A0`) on a far plane (`wp_camera_new`, `0x2BC4C8`:
/// 300 m, a first query to come).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FarQuery {
    /// How far the query has moved (cm, horizontally) since its value last
    /// matched a record; [`FIRST`] before its first query.
    moved: f32,
    last: (f32, f32),
    /// The far plane (cm; the setting's current value, `+0x08`).
    pub far: f32,
}

/// A query's distance before its first query (`wp_query_init`, and what
/// `wp_queries_restart`, `0x2C0110`, puts back): the next query snaps.
const FIRST: f32 = -99_999.0;
/// The camera setting's default (`0x2BDE20`, `gp−0x42B0`): 300 m.
const PAINTED_FAR: f32 = 30_000.0;

impl Default for FarQuery {
    fn default() -> Self {
        FarQuery { moved: FIRST, last: (0.0, 0.0), far: PAINTED_FAR }
    }
}

impl FarQuery {
    /// Every query snaps at its next (`wp_queries_restart`, `0x2C0110`): a
    /// rider's machine reset (`machine_reset`, `0x111890`: a respawn, a
    /// restart, a teleport) or the screen transition nearly opaque
    /// (`transition_draw`, `0x2E4510`, at 0.93).
    pub fn restart(&mut self) {
        self.moved = FIRST;
    }

    /// `wp_query_at` (`0x2C04A0`) with no factor of its own (−99999), on the
    /// location's WorldPainter: the distance moved since the last query is
    /// added (but not before the first); with the camera layer and a record
    /// of its type under (x, y), the far plane matching the record's resets
    /// the distance, then the first query snaps to it, a rate r ≥ 0 snaps
    /// once the query has moved r (the distance back to 0), and otherwise it
    /// blends by r²: far += (value − far) r². A record of another type
    /// leaves it; no block, layer or record puts back the default (and the
    /// distance to 0).
    pub fn at(&mut self, painter: Option<&painter::Painter>, x: f32, y: f32) -> f32 {
        let first = self.moved == FIRST;
        if !first {
            self.moved += ((self.last.0 - x) * (self.last.0 - x) + (self.last.1 - y) * (self.last.1 - y)).sqrt();
        }
        self.last = (x, y);
        let record = painter.and_then(|p| p.layer(painter::setting::CAMERA)).and_then(|l| l.record(x, y));
        let Some((kind, rate, value)) = record.and_then(|r| Some((r.kind, r.rate()?, r.value(1)?))) else {
            (self.moved, self.far) = (0.0, PAINTED_FAR);
            return self.far;
        };
        if kind != painter::setting::CAMERA as u32 {
            return self.far;
        }
        if self.far == value {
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
        // `wp_camera_blend` (`0x2BCBD0`; the value also becomes the
        // target, which nothing reads).
        self.far = f * f * value + (1.0 - f * f) * self.far;
        self.far
    }
}

/// One chase algorithm's numbers (its method `+0x28`, e.g. `0x176E80` for
/// DEFAULT_3), by the stage that takes them.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Params {
    /// The algorithm's id (0x3C, 0x3D, 0x3E).
    pub id: u32,
    /// `0x1625D8`: the horizontal velocity's smoothing, k from p1 to p2 as
    /// the travel's |z| goes from p3 to p4 (p5–p8 on powder and surface 13).
    pub smooth: [f32; 8],
    /// `0x163080`: the distance p1, its growth p2 with the speed past p3
    /// (× its square root), the boost kick p4 decaying by p5 a tick, the
    /// smoothing growing p6 and shrinking p7.
    pub dist: [f32; 7],
    /// `0x1632E0`: the height: p1 × the speed past 50 km/h (× its square
    /// root) − p2, plus the larger of the tuck's p4 and the boost's p3;
    /// smoothed by p5.
    pub height: [f32; 5],
    /// `0x163420`: the field of view, p2 × π/4 (p1, p3 its speed and boost
    /// terms: none here), smoothed by p4 on the snow.
    pub fov: [f32; 4],
    /// `0x162C00`: the look-at's height over the hips, p1 + p2 at speed +
    /// p4 × boost + p3 × crouch, smoothed by p5.
    pub look: [f32; 5],
    /// `0x163668`: the takeoff bump's size p1 × p3 (the landing's p3), the
    /// time p2 the landing's bump takes over, the decay p4 after a long
    /// flight.
    pub bump: [f32; 4],
    /// `0x1648E8`: the quarter-pipe pivot's time back (s).
    pub pivot: f32,
    /// `0x164710`: on a rail, the camera drawn to p1 above the line behind,
    /// smoothed by p2.
    pub rail: [f32; 2],
    /// The height term's starting value (method `+0x68`).
    pub height0: f32,
}

const SMOOTH: [f32; 8] = [0.271_361_35, 0.9, 0.294_207_22, 0.851_393, 0.85, 0.97, 0.1, 0.6];

/// DEFAULT_2 (id 0x3C, `0x176B80`): the Near camera.
pub const NEAR: Params = Params {
    id: 0x3C,
    smooth: SMOOTH,
    dist: [222.84578, 5.916395, 76.68663, 5.25, 1.766_839_7, 0.923_978_03, 0.907_415],
    height: [5.748_742, 27.034973, 8.820_35, 7.998_478, 0.978_391_77],
    fov: [0.0, 0.965_179_4, 1.0, 0.95],
    look: [57.041004, 1.552_131_2, 10.378138, 10.066483, 0.924_190_8],
    bump: [1.840_967, 2.494_721, 0.094_935_82, 0.854_659],
    pivot: 1.526_911_6,
    rail: [120.85977, 0.970_698_2],
    height0: 61.68796,
};

/// DEFAULT_3 (id 0x3D, `0x176E80`): the Mid camera, the default.
pub const MID: Params = Params {
    id: 0x3D,
    smooth: SMOOTH,
    dist: [300.92493, 11.549837, 76.68663, 10.755208, 1.766_839_7, 0.923_978_03, 0.907_415],
    height: [11.678784, 31.225603, 11.392387, 9.334_69, 0.978_391_77],
    fov: [0.0, 0.959_907_8, 1.0, 0.95],
    look: [31.102573, 0.374_691_28, 12.332657, 10.589058, 0.924_190_8],
    bump: [1.811_017_3, 2.494_721, 0.136_414_5, 0.853_668_3],
    pivot: 1.526_911_6,
    rail: [146.389, 0.970_698_2],
    height0: 61.68796,
};

/// DEFAULT_4 (id 0x3E, `0x177180`): the Far camera.
pub const FAR: Params = Params {
    id: 0x3E,
    smooth: SMOOTH,
    dist: [505.79816, 11.549837, 76.68663, 11.381945, 1.766_839_7, 0.923_978_03, 0.907_415],
    height: [13.021197, 98.84776, 12.293619, 13.058301, 0.978_391_77],
    fov: [0.0, 0.965_348, 1.0, 0.95],
    look: [50.02703, 2.578_105_2, 13.977444, 10.748768, 0.924_190_8],
    bump: [1.878_627_1, 2.494_721, 0.102_133_89, 0.859_991_13],
    pivot: 1.526_911_6,
    rail: [167.94658, 0.970_698_2],
    height0: 61.68796,
};

/// The travel-direction filter's coefficients (`+0x380`, `+0x384`, `+0x388`).
const FILTER: [f32; 3] = [0.011_394_524, 0.0, 0.001_278_508_5];

/// Stage 1 (`0x1625D8`, each algorithm's frame set-up): the camera's
/// velocity, from the last velocity worth keeping (`+0x1B0`) and the
/// smoothed horizontal velocity (`+0x100`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct Velocity {
    saved: Vec3,
    flat: Vec3,
}

impl Velocity {
    fn new(t: &Target) -> Self {
        Velocity { saved: t.forward, flat: Vec3::new(t.vel.x, t.vel.y, 0.0) }
    }

    /// The velocity kept above 27.8 cm/s; its horizontal part smoothed,
    /// harder the steeper the travel (and on powder by other numbers); with
    /// the vertical part, the camera's velocity.
    fn step(&mut self, t: &Target, s: &[f32; 8]) -> Vec3 {
        let mut v = t.vel;
        if v.length() < 27.777_779 {
            v = self.saved;
        }
        self.saved = v;
        let mut flat = Vec3::new(v.x, v.y, 0.0);
        let rise = Vec3::new(0.0, 0.0, v.z);
        let vdir = v.normalize_or_zero();
        let (k0, k1, z0, z1) = if matches!(t.surface, 2 | 3 | 13) { (s[4], s[5], s[6], s[7]) } else { (s[0], s[1], s[2], s[3]) };
        let tz = ((vdir.z.abs() - z0) / (z1 - z0)).clamp(0.0, 1.0);
        let k = k0 + (k1 - k0) * tz;
        if t.mode == Mode::Air && flat.length() < 27.777_779 {
            flat = self.flat;
        }
        self.flat = self.flat * k + flat * (1.0 - k);
        self.flat + rise
    }
}

/// A chase algorithm (DEFAULT_2/3/4): its state (its object, 0x390 bytes).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chase {
    pub params: Params,
    /// The camera (`+0x40`), the point it looks at (`+0x20`), the field of
    /// view (the horizontal half-angle, rad, `+0x00`; [`vertical_fov`]).
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    vel: Velocity,
    /// The smoothed travel direction (`+0x80`), the last velocity (`+0x1C0`)
    /// and the filter on how fast it turns (`+0x340`…`+0x37C`).
    dir: Vec3,
    last_vel: Vec3,
    raw: [f32; 5],
    filtered: [f32; 5],
    residual: [f32; 5],
    slot: usize,
    /// The distance (`+0x1D0`), the boost kick and the boost last tick
    /// (`+0x1E8`, `+0x1EC`).
    dist: f32,
    kick: f32,
    last_boost: f32,
    /// The height term (`+0x1D4`) and its tuck part held in the air (`+0x204`).
    height: f32,
    tuck: f32,
    /// The field of view's scale (`+0x1DC`).
    fov_scale: f32,
    /// After a stall: the time since (`+0x1E0`) and the offset kept (`+0xB0`).
    arc_time: f32,
    arc_offset: Vec3,
    /// The look-at's height (`+0x1E4`) and its crouch part held in the air
    /// (`+0x208`).
    look_height: f32,
    look_crouch: f32,
    /// The rail pull (`+0xC0`).
    rail_pull: Vec3,
    /// The stopped camera (`+0x300`, `+0x248`, `+0x1A0`).
    stop_state: u8,
    stop_weight: f32,
    stop_offset: Vec3,
    /// Stage 3: ticks so far, the last tick in the air (`+0x2CC`), in the
    /// air last tick (`+0x2D4`).
    ticks: i64,
    last_air: i64,
    in_air: bool,
    bumps: Bumps,
    pivot: Pivot,
    /// The sanity check fired: reset before the next tick (`+0x2F0`).
    reset: bool,
    /// The pitch the lag keeps from tick to tick (`+0x1D8`; 0 from the
    /// constructor, kept through resets).
    pitch: f32,
}

/// A cubic spline through points (`0x31D1C8`, or `0x31D200` with end
/// slopes; solved by `0x31D378`, read by `0x31D9A8`): natural, or clamped.
/// Each segment `j` is a + b u + c u² + d u³, u = x − x[j]; below the first
/// point the first segment runs on, past the last the last.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
struct Spline {
    x: Vec<f32>,
    a: Vec<f32>,
    b: Vec<f32>,
    c: Vec<f32>,
    d: Vec<f32>,
}

impl Spline {
    fn new(points: &[(f32, f32)], slopes: Option<(f32, f32)>) -> Self {
        let n = points.len() - 1;
        let x: Vec<f32> = points.iter().map(|p| p.0).collect();
        let a: Vec<f32> = points.iter().map(|p| p.1).collect();
        let h: Vec<f32> = (0..n).map(|i| x[i + 1] - x[i]).collect();
        let mut alpha = vec![0.0; n + 1];
        for i in 1..n {
            alpha[i] = 3.0 / h[i] * (a[i + 1] - a[i]) - 3.0 / h[i - 1] * (a[i] - a[i - 1]);
        }
        let (mut l, mut mu, mut z) = (vec![1.0; n + 1], vec![0.0; n + 1], vec![0.0; n + 1]);
        if let Some((s0, sn)) = slopes {
            alpha[0] = 3.0 * (a[1] - a[0]) / h[0] - 3.0 * s0;
            alpha[n] = 3.0 * sn - 3.0 * (a[n] - a[n - 1]) / h[n - 1];
            (l[0], mu[0], z[0]) = (2.0 * h[0], 0.5, alpha[0] / (2.0 * h[0]));
        }
        for i in 1..n {
            l[i] = 2.0 * (x[i + 1] - x[i - 1]) - h[i - 1] * mu[i - 1];
            mu[i] = h[i] / l[i];
            z[i] = (alpha[i] - h[i - 1] * z[i - 1]) / l[i];
        }
        let mut c = vec![0.0; n + 1];
        if slopes.is_some() {
            l[n] = h[n - 1] * (2.0 - mu[n - 1]);
            z[n] = (alpha[n] - h[n - 1] * z[n - 1]) / l[n];
            c[n] = z[n];
        }
        let (mut b, mut d) = (vec![0.0; n], vec![0.0; n]);
        for j in (0..n).rev() {
            c[j] = z[j] - mu[j] * c[j + 1];
            b[j] = (a[j + 1] - a[j]) / h[j] - h[j] * (c[j + 1] + 2.0 * c[j]) / 3.0;
            d[j] = (c[j + 1] - c[j]) / (3.0 * h[j]);
        }
        Spline { x, a, b, c, d }
    }

    fn at(&self, t: f32) -> f32 {
        if self.b.is_empty() {
            return 0.0;
        }
        let j = (0..self.b.len()).rev().find(|&j| t >= self.x[j]).unwrap_or(0);
        let u = t - self.x[j];
        self.a[j] + u * (self.b[j] + u * (self.c[j] + u * self.d[j]))
    }
}

/// The bump curves' shape (`0x163668`): x (s) and the look-at's and the
/// camera's values (cm, × the bump's size and the distance / 300).
const BUMP_LOOK: [(f32, f32); 13] = [
    (0.0, 0.0),
    (0.33, -121.13467),
    (0.66, -217.74011),
    (0.998_885_45, -254.97467),
    (1.33, -250.59221),
    (1.66, -193.38156),
    (2.0, -63.029514),
    (2.33, 110.80419),
    (2.66, 307.4677),
    (3.0, 496.44952),
    (3.33, 689.6501),
    (3.66, 820.5334),
    (4.0, 849.3922),
];
const BUMP_EYE: [(f32, f32); 13] = [
    (0.0, 0.0),
    (0.33, -22.06366),
    (0.66, -34.630375),
    (1.0, 13.823331),
    (1.3290001, 92.12851),
    (1.6595, 213.19124),
    (2.000_067_2, 383.46198),
    (2.333_711_6, 624.283),
    (2.660_385_6, 813.0821),
    (3.0, 977.6587),
    (3.33, 1070.9467),
    (3.659_675_4, 1104.7699),
    (4.0, 1131.4308),
];

/// The bump curves scaled: x by `span` / 4, the values by `size`.
fn bump_curve(shape: &[(f32, f32); 13], span: f32, size: f32) -> Spline {
    let k = span * 0.25;
    Spline::new(&shape.map(|(x, y)| (x * k, y * size)), None)
}

/// Stage 11's state (`0x163668`): the takeoff countdown (`+0x2C4`); the
/// takeoff bump (`+0x2E8`, its time `+0x218`, look-at and camera values
/// `+0x21C`, `+0x220`, curves `+0x31C`, `+0x328`) and the landing bump
/// (`+0x2E0`, its time `+0x1F4` to `+0x200`, values `+0x20C`, `+0x210`,
/// curves `+0x304`, `+0x310`); the kick's share (`+0x228`); landed
/// (`+0x2E4`) and the decay then (`+0x224`).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
struct Bumps {
    countdown: i32,
    takeoff: bool,
    takeoff_time: f32,
    takeoff_look: f32,
    takeoff_eye: f32,
    takeoff_curves: (Spline, Spline),
    landing: bool,
    landing_time: f32,
    landing_end: f32,
    landing_look: f32,
    landing_eye: f32,
    landing_curves: (Spline, Spline),
    kick: f32,
    landed: bool,
    decay: f32,
}

/// Stage 12's state (`0x1648E8`): the pivot asked for (`+0x2D0`) and set
/// up (`+0x2D8`); the time since the takeoff (`+0x22C`), the pivot's time
/// (`+0x230`) and time so far (`+0x234`), its angle (`+0x238`) about the
/// axis (`+0x130`), the offset it turns (`+0x110`), turned (`+0x140`), the
/// part along the launch direction (`+0x150`) and its share now
/// (`+0x160`), the curve (`+0x334`); the time back (`+0x23C`), and a
/// second blend from it into a new pivot (`+0x240`, `+0x244`, `+0x170`,
/// `+0x180`).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
struct Pivot {
    on: bool,
    ready: bool,
    time: f32,
    span: f32,
    u: f32,
    angle: f32,
    axis: Vec3,
    offset: Vec3,
    turned: Vec3,
    along: Vec3,
    along_now: Vec3,
    curve: Spline,
    back: f32,
    again: f32,
    again_span: f32,
    held: Vec3,
    shift: Vec3,
}

/// smoothstep, held to 1.
fn ease(t: f32) -> f32 {
    let t2 = t * t;
    (t2 * 3.0 - 2.0 * t2 * t).min(1.0)
}

impl Chase {
    /// A new algorithm activated on a target: the chase base's constructor
    /// (`cam_chase_base_new`, `0x162388`: the distance 200, the fov scale 1,
    /// the stall's time 10, the pitch level, the rest zero), then the reset
    /// (`cam_algo_create` → slot `+0x20`).
    pub fn new(params: Params, target: &Target) -> Self {
        let mut c = Chase {
            params,
            eye: Vec3::ZERO,
            look: Vec3::ZERO,
            fov: std::f32::consts::FRAC_PI_4,
            vel: Velocity { saved: Vec3::ZERO, flat: Vec3::ZERO },
            dir: Vec3::ZERO,
            last_vel: Vec3::ZERO,
            raw: [0.0; 5],
            filtered: [0.0; 5],
            residual: [0.0; 5],
            slot: 0,
            dist: 200.0,
            kick: 0.0,
            last_boost: 0.0,
            height: 0.0,
            tuck: 0.0,
            fov_scale: 1.0,
            arc_time: 10.0,
            arc_offset: Vec3::ZERO,
            look_height: 0.0,
            look_crouch: 0.0,
            rail_pull: Vec3::ZERO,
            stop_state: 0,
            stop_weight: 0.0,
            stop_offset: Vec3::ZERO,
            ticks: 0,
            last_air: i64::MIN / 2,
            in_air: false,
            bumps: Bumps::default(),
            pivot: Pivot::default(),
            reset: false,
            pitch: 0.0,
        };
        c.reset(target);
        c
    }

    /// Activates the algorithm on a target (DEFAULT_3's `0x177050`): the
    /// chase base's reset (`0x166CD0`: the travel direction the forward,
    /// the stopped camera half faded in on an offset 250 cm along the
    /// forward, the bumps and the pivot off, then a compute and the
    /// orientation), the travel direction tilted down behind the rider
    /// (`0x1665C0`: 559.7 cm along the forward, 300 down), and a second
    /// compute. The distance (`+0x1D0`), the lag's pitch, the airborne flag
    /// (`+0x2D4`) and the bumps' times and curves are kept.
    fn reset(&mut self, t: &Target) {
        let f = t.forward;
        self.arc_time = 10.0;
        self.fov_scale = 1.0;
        self.look_height = 0.0;
        self.rail_pull = Vec3::ZERO;
        self.dir = f;
        self.height = self.params.height0;
        (self.kick, self.last_boost, self.tuck, self.look_crouch) = (0.0, 0.0, 0.0, 0.0);
        let p = &mut self.pivot;
        (p.on, p.ready, p.back, p.again, p.again_span, p.held) = (false, false, 0.0, 0.0, 0.0, Vec3::ZERO);
        let b = &mut self.bumps;
        (b.countdown, b.kick, b.landed, b.decay) = (-1, 1.0, true, 0.92);
        (b.takeoff, b.landing) = (false, false);
        (b.takeoff_look, b.takeoff_eye, b.landing_look, b.landing_eye) = (0.0, 0.0, 0.0, 0.0);
        // The last tick in the air (`+0x2CC`) 0: long ago.
        self.last_air = i64::MIN / 2;
        (self.stop_state, self.stop_weight, self.stop_offset) = (1, 0.5, f * 250.0);
        self.reset = false;
        (self.raw, self.filtered, self.residual, self.slot) = ([0.0; 5], [0.0; 5], [0.0; 5], 0);
        self.last_vel = f * 2.0;
        self.vel = Velocity::new(t);
        self.compute(t);
        self.orient(t);
        self.dir = (f * 559.744 - Vec3::Z * 300.0).normalize_or(f);
        self.compute(t);
    }

    /// The orientation (`cam_algo_orient`, `0x166298`): the pitch lag (these
    /// algorithms ask for it), then the sanity check (`cam_orient_sanity`,
    /// `0x1665A0`; the lag ends in the same check, and a second finds
    /// nothing more to do).
    fn orient(&mut self, t: &Target) {
        pitch_lag(&mut self.pitch, self.eye, &mut self.look, t.hips);
        self.sanity(t);
    }

    /// Stage 11 (`0x163668`): in the air the look-at and camera rise and
    /// fall along fixed curves, a takeoff bump by the time since the
    /// takeoff (scaled by the ollie's kick) and, once a landing is predicted
    /// for a long flight, a landing bump over the flight, faded in over p2;
    /// on the ground they decay. The camera keeps its distance (at least
    /// 50 cm).
    fn bump(&mut self, t: &Target, air: bool) {
        let p = self.params.bump;
        let d0 = self.look.distance(self.eye);
        let b = &mut self.bumps;
        if air && !self.pivot.on {
            let mut start = 0.0;
            b.countdown -= 1;
            if b.countdown > 0 && t.landing.is_some() {
                start = (16 - b.countdown) as f32 / 60.0;
                b.countdown = 0;
            }
            if b.countdown == 14 {
                b.takeoff_time = 1.0 / 60.0;
                b.kick = ((t.kick - 300.0) / 200.0).clamp(0.0, 1.0);
                let size = p[2] * p[0] * b.kick;
                if size > 0.0 {
                    b.takeoff_curves = (bump_curve(&BUMP_LOOK, 4.0, size), bump_curve(&BUMP_EYE, 4.0, size));
                    b.takeoff = true;
                    b.landed = false;
                }
            }
            if b.countdown == 0 {
                b.landing_time = start;
                let span = t.flight_time;
                let long = if span < 1.7 { 0.0 } else { ease(((span - 1.7) / 1.1).min(1.0)) };
                let size = p[2] * long * b.kick;
                if size > 0.0 {
                    b.landing_curves = (bump_curve(&BUMP_LOOK, span, size), bump_curve(&BUMP_EYE, span, size));
                    b.landing = true;
                    b.landing_end = span;
                    b.landed = false;
                }
            }
        }
        if b.takeoff {
            b.takeoff_time = if b.takeoff_time < 3.983_333_3 { (b.takeoff_time + 1.0 / 60.0).min(4.0) } else { 4.0 };
            (b.takeoff_look, b.takeoff_eye) = (b.takeoff_curves.0.at(b.takeoff_time), b.takeoff_curves.1.at(b.takeoff_time));
        }
        if b.landing {
            b.landing_time = if b.landing_end - 1.0 / 60.0 <= b.landing_time { b.landing_end } else { (b.landing_time + 1.0 / 60.0).min(b.landing_end) };
            (b.landing_look, b.landing_eye) = (b.landing_curves.0.at(b.landing_time), b.landing_curves.1.at(b.landing_time));
        }
        if !air {
            if !b.landed {
                // The decay by the flight's length and how square the
                // landing was: slower after long flights and grazing ones.
                let f = if b.takeoff_time < 1.2 { 0.0 } else { (b.takeoff_time - 1.2).min(1.0) };
                let v = f * p[3] + (1.0 - f) * 0.93;
                let a = t.landing_angle;
                let g = if a < 1.05 { 0.0 } else { ((a - 1.05) / 0.35).min(1.0) };
                b.decay = g * (v + (1.0 - v) * 0.5) + (1.0 - g) * v;
            }
            (b.landing, b.landed, b.takeoff) = (false, true, false);
        }
        if b.landed {
            b.landing_look *= b.decay;
            b.landing_eye *= b.decay;
            b.takeoff_look *= b.decay;
            b.takeoff_eye *= b.decay;
        }
        let w = if b.landing { (b.landing_time / p[1]).min(1.0) } else { 0.0 };
        let k = d0 * 0.003_333_333_4;
        self.look.z += k * (w * b.landing_look + (1.0 - w) * b.takeoff_look);
        self.eye.z += k * (w * b.landing_eye + (1.0 - w) * b.takeoff_eye);
        self.sanity(t);
        let d = self.look.distance(self.eye);
        self.eye = self.look - (self.look - self.eye) * (d0.max(50.0) / d);
    }

    /// Stage 12 (`0x1648E8`): the quarter-pipe pivot. Once the landing is
    /// predicted, the offset from the camera to the look-at turns over the
    /// flight's rest (at least 2.3 s) along a curve, toward its mirror
    /// image across the wall (the launch direction), the look-at moving to
    /// the hips over the first 0.3 of it; on the ground the camera comes
    /// back over p (1.53 s). Then it keeps 0.6 of its old distance.
    fn pivot(&mut self, t: &Target, vel: Vec3) {
        let back_time = self.params.pivot;
        let (d0, eye0) = ((self.look - self.eye).length(), self.eye);
        let pv = &mut self.pivot;
        if !pv.on {
            if pv.back > 0.0 {
                pv.back = (pv.back - 1.0 / 60.0).max(0.0);
                let s = ease(pv.back / back_time);
                let before = self.look;
                self.look = self.look * (1.0 - s) + t.hips * s;
                self.eye = self.eye * (1.0 - s) + (t.hips - pv.turned + pv.along_now) * s;
                pv.held = self.look - self.eye;
                pv.shift = self.look - before;
                (pv.again, pv.again_span) = (pv.back, pv.back);
            }
        } else {
            if !pv.ready {
                pv.time += 1.0 / 60.0;
                if let Some(landing) = t.landing {
                    let l = self.look - self.eye;
                    let dl = l.length();
                    pv.offset = l;
                    pv.span = (landing - pv.time).max(2.3);
                    pv.back = back_time;
                    pv.u = 0.0;
                    let n = t.launch;
                    let mut side = Vec3::Z.cross(n).normalize_or_zero();
                    if side.dot(vel) < 0.0 {
                        side = -side;
                    }
                    let side = side * dl;
                    let nn = n.dot(n).max(1e-12);
                    let mut r = l - n * (2.0 * l.dot(n) / nn);
                    r.z = -r.z;
                    if r.dot(r) <= 0.0 {
                        r = side;
                    }
                    r = r * 0.8 + side * 0.2;
                    r *= dl / r.length().max(1e-6);
                    pv.along = n * (r.dot(n) / nn);
                    let off = r - pv.along;
                    if off.length_squared() < 40_000.0 {
                        let flat = Vec3::new(off.x, off.y, 0.0);
                        let fl = flat.length();
                        if fl > 1.0 {
                            r += flat * (200.0 / fl);
                            r -= Vec3::Z * 100.0;
                        }
                    }
                    pv.axis = l.cross(r).normalize_or_zero();
                    let m = (l.length_squared() * r.length_squared()).sqrt();
                    pv.angle = if m < 0.001 { 0.0 } else { (l.dot(r) / m).clamp(-1.0, 1.0).acos() };
                    let ys = [0.0, 0.063_972_59, 0.307_852_5, 0.552_838_5, 0.657_742_5, 0.728_873_6, 0.827_086_87, 0.941_438_44, 1.0];
                    let pts: Vec<(f32, f32)> = ys.iter().enumerate().map(|(i, &y)| (i as f32 * 0.125, y)).collect();
                    pv.curve = Spline::new(&pts, Some((0.0, 0.0)));
                    pv.ready = true;
                }
            }
            if pv.ready {
                pv.u += 1.0 / 60.0;
                if pv.u < pv.span {
                    let k = pv.curve.at(pv.u / pv.span);
                    pv.turned = glam::Quat::from_axis_angle(pv.axis, k * pv.angle) * pv.offset;
                    pv.along_now = pv.along * k;
                }
                let s = ease((pv.u / (pv.span * 0.3)).clamp(0.0, 1.0));
                self.look = self.look * (1.0 - s) + t.hips * s;
                self.eye = self.look - pv.turned + pv.along_now;
            }
            if pv.again > 0.0 && pv.again_span > 0.0 {
                pv.again = (pv.again - 1.0 / 60.0).max(0.0);
                let f = ease(pv.again / pv.again_span);
                let o = (self.look - self.eye) * (1.0 - f) + pv.held * f;
                self.look += pv.shift * f;
                self.eye = self.look - o;
            }
        }
        let d = self.look.distance(self.eye);
        let keep = d0 * 0.6;
        if d < keep {
            self.eye = if d > 1.0 { self.look - (self.look - self.eye) * (keep / d) } else { eye0 };
        }
        self.sanity(t);
    }

    /// The camera within 20 cm of the look-at, or lost (beyond 10²⁰ or not
    /// a number): put back 200 cm behind the hips and 50 cm up, and the
    /// algorithm reset before its next tick (`0x1681C0`, after each stage).
    fn sanity(&mut self, target: &Target) {
        let d = self.look.distance(self.eye);
        if !(20.0..=1e20).contains(&d) {
            self.eye = target.hips - target.forward * 200.0 + Vec3::Z * 50.0;
            self.look = target.hips;
            self.reset = true;
        }
    }

    /// A tick (`cam_algo_tick`, `0x162558`): the reset if the sanity check
    /// asked for one, the compute and the orientation.
    pub fn step(&mut self, t: &Target) {
        // The game's tick, which stage 3 reads: the same for a reset's two
        // computes.
        self.ticks += 1;
        if self.reset {
            self.reset(t);
        }
        self.compute(t);
        self.orient(t);
    }

    /// The compute (the method `+0x28`): the stages of DEFAULT_3's
    /// `0x176E80` (the others differ only in their numbers).
    fn compute(&mut self, t: &Target) {
        let p = self.params;
        let (air, arc, rail) = (t.mode == Mode::Air, t.mode == Mode::Arc, t.mode == Mode::Rail);

        // `0x1625D8`: the camera's velocity.
        let vel = self.vel.step(t, &p.smooth);
        let speed = vel.length();

        // `0x162A90`: on leaving the ground, a launch off a near-vertical
        // wall rising at over 0.85 of the speed asks for the quarter-pipe
        // pivot, and after more than 30 ticks on the ground the takeoff
        // countdown starts (15).
        if !air {
            if self.in_air {
                self.in_air = false;
                self.pivot.on = false;
                self.pivot.ready = false;
            }
        } else {
            if !self.in_air {
                if speed > 0.0 && vel.z / speed > 0.85 && t.prev_normal.z < 0.1 {
                    self.pivot.time = 0.0;
                    self.pivot.on = true;
                }
                self.in_air = true;
                if !self.bumps.landing && self.ticks - self.last_air > 30 {
                    self.bumps.countdown = 15;
                }
            }
            self.last_air = self.ticks;
        }

        // `0x162BF0`: the look-at starts at the hips.
        self.look = t.hips;

        // `0x162CE8`: the travel direction follows the camera's velocity,
        // faster the more it has been turning (a filtered angle).
        if speed > 27.777_779 {
            let mut v = t.vel;
            if v.length_squared() < 1.0 {
                v = self.last_vel;
            }
            self.last_vel = v;
            let m = self.dir.length() * v.length();
            let theta = if m < 0.001 { 0.0 } else { std::f32::consts::FRAC_PI_2 - (self.dir.dot(v) / m).clamp(-1.0, 1.0).asin() };
            let x = (theta - 0.190_824_78).max(0.0);
            let i = self.slot;
            let (y_prev, x_prev) = (self.filtered[(i + 4) % 5], self.raw[(i + 4) % 5]);
            let sum: f32 = self.residual.iter().sum();
            self.raw[i] = x;
            let y = y_prev + (x - y_prev) * FILTER[0] + sum * FILTER[1] + (x_prev - x) * FILTER[2];
            self.filtered[i] = y;
            self.residual[i] = x - y;
            self.slot = (i + 1) % 5;
            let mut w = (1.0 - (y * 2.521_413).clamp(0.0, 1.0)) * 0.039_464_056 + 0.955_526_6;
            // In world sections 11–13 (the half-pipes, `Rider+0x434`) it
            // follows slower still.
            if (11..=13).contains(&t.section) {
                w = w.sqrt().sqrt();
            }
            self.dir = self.dir * w + vel / speed * (1.0 - w);
        }
        let dir = self.dir.normalize_or(t.forward);

        // `0x163080`: the distance, longer with speed (and a boost kick),
        // the camera behind the hips along the travel.
        let d = &p.dist;
        let over = (speed - d[2]).max(0.0);
        let far = d[0].max(d[0] + d[1] * over * 1e-4 * over.sqrt());
        if self.last_boost < t.boost {
            self.kick = d[3] * t.boost.sqrt();
        }
        let b = (self.kick - d[4]).max(0.0);
        (self.last_boost, self.kick) = (t.boost, b);
        let want = (5.0 * d[0]).min(far) + b;
        let k = if want < self.dist { d[6] } else { d[5] };
        self.dist = k * self.dist + (1.0 - k) * want;
        self.eye = self.look - dir * self.dist;
        self.sanity(t);

        // `0x1632E0`: the height: up at low speed, down at speed, lower
        // tucked at speed or boosting.
        let h = &p.height;
        let over = (speed - 1388.8889).max(0.0);
        let ramp = ((speed - 833.3334) / 833.3334).clamp(0.0, 1.0);
        let tuck = if !air { ramp * ramp * h[3] * (t.crouch - 0.5) } else { self.tuck };
        self.tuck = tuck;
        let boost = h[2] * t.boost.sqrt();
        let want = h[0] * over * 1e-4 * over.sqrt() - h[1] + tuck.max(boost);
        self.height = h[4] * self.height + (1.0 - h[4]) * want;
        self.eye.z -= self.height;
        self.sanity(t);

        // `0x163420`: the field of view.
        let f = &p.fov;
        let k = match t.mode {
            Mode::Air => 1.0,
            Mode::Ground => f[3],
            _ => 0.999,
        };
        self.fov_scale = k * self.fov_scale + (1.0 - k) * (f[0] * speed * 1e-7 * speed + 1.0 + (f[2] - 1.0) * t.boost);
        self.fov = f[1] * std::f32::consts::FRAC_PI_4 * self.fov_scale;
        self.sanity(t);

        // `0x1634C0`: after a stall the camera comes back from where the
        // stall left it over 2 s.
        if !arc {
            if self.arc_time < 5.0 {
                self.arc_time += 1.0 / 60.0;
                if self.arc_time < 2.003_680_7 {
                    let s = ease(self.arc_time / 2.003_680_7);
                    self.eye = (self.look - self.arc_offset) * (1.0 - s) + self.eye * s;
                }
            }
        } else {
            self.arc_offset = self.look - self.eye;
            self.arc_time = 0.0;
        }
        self.sanity(t);

        // `0x162C00`: the look-at above the hips.
        let l = &p.look;
        let x = ((speed - 1388.8889).max(0.0) * 0.000_514_285_7).min(1.0);
        let crouch = if !air { t.crouch } else { self.look_crouch };
        self.look_crouch = crouch;
        self.look_height = l[4] * self.look_height + (1.0 - l[4]) * (l[0] + x * l[1] + t.boost * l[3] + l[2] * crouch);
        self.look.z += self.look_height;
        self.sanity(t);

        self.bump(t, air);
        self.pivot(t, vel);

        // `0x164710`: on a rail, drawn toward the line behind, raised.
        let r = &p.rail;
        let pull = if rail && speed > 0.0 {
            let d = self.look.distance(self.eye);
            self.look - vel / speed * d + Vec3::Z * r[0] - self.eye
        } else {
            Vec3::ZERO
        };
        self.rail_pull = r[1] * self.rail_pull + (1.0 - r[1]) * pull;
        self.eye += self.rail_pull;
        self.sanity(t);

        // `0x164418`: slower than 15 km/h on the snow, the camera holds its
        // offset and looks at the hips, fading in and out over 1.5 s.
        let slow = speed * 0.036 < 15.0 && !air && !arc;
        match (self.stop_state, slow) {
            (3, true) => (self.stop_state, self.stop_weight, self.stop_offset) = (0, 0.0, self.look - self.eye),
            (2, false) => (self.stop_state, self.stop_weight) = (1, 1.0),
            (0, false) => self.stop_state = 1,
            (1, true) => self.stop_state = 0,
            _ => {}
        }
        match self.stop_state {
            0 => {
                self.stop_weight = (self.stop_weight + (1.0 / 60.0) / 1.5).min(1.0);
                if self.stop_weight == 1.0 {
                    self.stop_state = 2;
                }
            }
            1 => {
                self.stop_weight = (self.stop_weight - (1.0 / 60.0) / 1.5).max(0.0);
                if self.stop_weight == 0.0 {
                    self.stop_state = 3;
                }
            }
            _ => {}
        }
        if self.stop_state != 3 {
            let s = ease(self.stop_weight);
            let now = self.look - self.eye;
            let mut o = now * (1.0 - s) + self.stop_offset * s;
            let len = o.length();
            if len > 0.0 {
                o *= (now.length() * 0.5 + len * 0.5) / len;
            }
            self.look = self.look * (1.0 - s) + t.hips * s;
            self.eye = self.look - o;
        }
        self.sanity(t);
    }
}

/// POST_RACE_1 (id 0x44, `cam_postrace_new` `0x178A58`, compute
/// `cam_postrace_compute` `0x178C20`): the finish camera. Made on the
/// rider's way across the ground (its velocity, or its forward under 1 cm/s,
/// flattened; +X when that is vertical); each tick a counter n runs 0…1099
/// and the way turns by φ = (1 − cos(2π n / 1100)) × 0.74827886 −
/// 0.74827886 about Z, so the view swings from −43° to +43° and back in
/// 18.3 s. It looks at the hips less 3 cm up from 126 cm back and 27 cm
/// down, or 326 back and 123 up when the race has more than one rider (the
/// riders' manager `+0x78`); π/4 wide, no pitch lag.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PostRace {
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    /// `+0x390`, `+0x3A0`.
    dir: Vec3,
    n: i32,
    wide: bool,
}

impl PostRace {
    pub fn new(t: &Target, wide: bool) -> Self {
        let mut d = if t.vel.length() > 1.0 { t.vel.normalize() } else { t.forward };
        d.z = 0.0;
        let dir = if d.length() > 0.01 { d / d.length() } else { Vec3::X };
        let mut p = PostRace { eye: Vec3::ZERO, look: Vec3::ZERO, fov: std::f32::consts::FRAC_PI_4, dir, n: 0, wide };
        p.reset(t);
        p
    }

    /// `cam_postrace_reset` (`0x178F00`, also as it's made): the chase
    /// base's reset (`0x166CD0`: a compute and the orientation, which turns
    /// nothing here), the travel direction (100, 100: unread) and a second
    /// compute. Its way and count are its own (`+0x390`, `+0x3A0`), kept:
    /// the swing goes on two ticks.
    fn reset(&mut self, t: &Target) {
        self.step(t);
        self.step(t);
    }

    pub fn step(&mut self, t: &Target) {
        const TAU: f32 = 6.2831855;
        self.n = (self.n + 1) % 1100;
        let a = self.n as f32 * 0.0009090909 * TAU;
        let a = a - (a * 0.15915494 + 0.5).floor() * TAU;
        let phi = (1.0 - a.cos()) * 0.74827886 + -0.74827886;
        let phi = phi - (phi * 0.15915494 + 0.5).floor() * TAU;
        let (s, c) = phi.sin_cos();
        let d = Vec3::new(c * self.dir.x - s * self.dir.y, s * self.dir.x + c * self.dir.y, self.dir.z);
        self.look = t.hips + Vec3::Z * -3.0;
        let (back, up) = if self.wide { (200.0, 150.0) } else { (0.0, 0.0) };
        self.eye = self.look - d * (back + 126.0) + Vec3::Z * (up + -27.0);
    }
}

/// The SPOKE algorithm (id 0x42, `0x177EC0`; compute `0x178278`): the
/// camera eases toward a point 250 cm back along a smoothed direction and
/// 30 cm up from the rider, looking 37 cm over it, with a π/4 field of view.
/// The chase controller brings it in for a stall and a few course triggers.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spoke {
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    vel: Velocity,
    /// The smoothed direction the camera stands back along (`+0x390`).
    dir: Vec3,
    /// The pitch lag's kept pitch (`+0x1D8`) and the sanity check's reset
    /// (`+0x2F0`), as the chase algorithms'.
    pitch: f32,
    reset: bool,
}

impl Spoke {
    /// A new SPOKE (its pitch level) activated on a target.
    pub fn new(t: &Target) -> Self {
        let mut s = Spoke { eye: Vec3::ZERO, look: Vec3::ZERO, fov: std::f32::consts::FRAC_PI_4, vel: Velocity::new(t), dir: t.forward, pitch: 0.0, reset: false };
        s.reset(t);
        s
    }

    /// `cam_spoke_reset` (`0x178450`): the direction the forward, the
    /// camera at its aim (by the target's velocity), the look-at 37 cm over
    /// the rider; the chase base's reset (`0x166CD0`: a compute and the
    /// orientation), the travel direction (unread here) and a second
    /// compute. The lag's pitch is kept.
    fn reset(&mut self, t: &Target) {
        self.dir = t.forward;
        self.eye = self.aim(t, t.vel);
        self.look = Self::point(t) + Vec3::Z * 37.0;
        self.vel = Velocity::new(t);
        self.reset = false;
        self.compute(t);
        self.orient(t);
        self.compute(t);
    }

    /// The orientation (`cam_algo_orient`, `0x166298`): the pitch lag (SPOKE
    /// asks for it, `0x177F38`), then the chase base's sanity check
    /// (`0x1681C0`): within 20 cm of the look-at or lost, the camera goes
    /// 200 cm behind the hips and 50 up, looking at them, and is reset
    /// before its next tick.
    fn orient(&mut self, t: &Target) {
        pitch_lag(&mut self.pitch, self.eye, &mut self.look, t.hips);
        let d = self.look.distance(self.eye);
        if !(20.0..=1e20).contains(&d) {
            self.eye = t.hips - t.forward * 200.0 + Vec3::Z * 50.0;
            self.look = t.hips;
            self.reset = true;
        }
    }

    /// The rider's point (`0x177F68`): 0.2 of the root and 0.8 of the hips.
    fn point(t: &Target) -> Vec3 {
        t.root * 0.2 + t.hips * 0.8
    }

    /// Where the camera heads (`0x178030`): the direction (in a stall's arc
    /// the spot's tangent, else the camera's velocity; the forward when
    /// under 0.01) turns the smoothed one by 4% a tick; the point 30 cm up
    /// and 250 cm back along it.
    fn aim(&mut self, t: &Target, vel: Vec3) -> Vec3 {
        let v = if t.mode == Mode::Arc { t.tangent } else { vel };
        let d = if v.length() < 0.01 { t.forward } else { v.normalize() };
        let s = self.dir * 0.96 + d * 0.04;
        self.dir = if s.length() < 0.02 { d } else { s.normalize() };
        Self::point(t) + Vec3::Z * 30.0 - self.dir * 250.0
    }

    /// A tick (`cam_algo_tick`, `0x162558`): the reset if asked for, the
    /// compute and the orientation.
    pub fn step(&mut self, t: &Target) {
        if self.reset {
            self.reset(t);
        }
        self.compute(t);
        self.orient(t);
    }

    /// The compute (`cam_spoke_compute`, `0x178278`): the camera keeps 0.988
    /// of where it was while within 150 cm of the look-at (last tick's,
    /// after the lag moved it), less the farther it is, none from 15 m (the
    /// square root of that in the arc: slower), the rest its aim.
    fn compute(&mut self, t: &Target) {
        let vel = self.vel.step(t, &SMOOTH);
        self.fov = std::f32::consts::FRAC_PI_4;
        let d = self.look.distance(self.eye);
        let f = if d < 150.0 {
            0.0
        } else if d <= 1500.0 {
            (d - 150.0) / 1350.0
        } else {
            1.0
        };
        let mut w = (1.0 - f) * 0.988;
        if t.mode == Mode::Arc {
            w = w.sqrt();
        }
        let aim = self.aim(t, vel);
        self.eye = self.eye * w + aim * (1.0 - w);
        self.look = Self::point(t) + Vec3::Z * 37.0;
    }
}

/// The chase algorithm the factory makes for an id (`cam_algo_create`,
/// `0x15D0E8`): 1 and 0x3E DEFAULT_4 (Far), 2 and 0x3C DEFAULT_2 (Near), 0
/// and most others DEFAULT_3 (Mid).
pub fn chase(id: u32) -> Params {
    match id {
        1 | 0x3E => FAR,
        2 | 0x3C => NEAR,
        _ => MID,
    }
}

/// The players' chosen cameras (`gp+0x1D60`, player 2's `+0x1D64`): Mid
/// (0x3D) from start-up (`cam_static_init`, `0x167468`), changed only by the
/// pause menu's camera option (`0x1FA280` → `cam_ctrl_choose`), and taken by
/// each race's chase controller when it's made (`cam_ctrl_init`,
/// `0x1619C0`): a choice carries over from race to race until the console
/// is reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Choices(pub [u32; 2]);

impl Default for Choices {
    fn default() -> Self {
        Choices([MID.id; 2])
    }
}

/// The chase base's sanity check (`0x1681C0`, its orientation `+0x40`
/// with the lag off, `+0x38`): within 20 cm of the look-at or lost, the
/// camera 200 cm behind the hips and 50 up, looking at them, reset before
/// its next tick.
fn sanity(eye: &mut Vec3, look: &mut Vec3, t: &Target) -> bool {
    let d = look.distance(*eye);
    if (20.0..=1e20).contains(&d) {
        return false;
    }
    *eye = t.hips - t.forward * 200.0 + Vec3::Z * 50.0;
    *look = t.hips;
    true
}

/// A Relative camera (ids 0x21–0x28 at (id − 0x21) × π/4, and the replay's
/// fixed four, 0x5E −π/8, 0x5F π/8, 0x60 −3π/4, 0x61 3π/4: the factory's
/// angles, gp−0x6CD4…; `cam_relative_new` `0x160BE0`, compute
/// `cam_relative_compute` `0x160C68`, reset `0x161040`): it stands 385.9 cm
/// from the hips at its angle from the way the rider goes (0 ahead looking
/// back, π behind) and 53.2 up, the look-at and the offset smoothed after
/// the first tick. No pitch lag.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Relative {
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    vel: Velocity,
    /// `+0x390`: the angle.
    angle: f32,
    /// `+0x394`: computed once since the reset.
    started: bool,
    /// `+0x3B0`: the last look-at; `+0x3A0` the last look-at − camera.
    last_look: Vec3,
    last_off: Vec3,
    reset: bool,
}

impl Relative {
    pub fn new(angle: f32, t: &Target) -> Self {
        let mut r = Relative { eye: Vec3::ZERO, look: Vec3::ZERO, fov: std::f32::consts::FRAC_PI_4, vel: Velocity::new(t), angle, started: false, last_look: Vec3::ZERO, last_off: Vec3::ZERO, reset: false };
        r.reset_on(t);
        r
    }

    /// `0x161040`: the chase reset (the velocity's state, a compute and the
    /// orientation), the travel direction (100, 100: unread by this
    /// camera), not started, a second compute. Unstarted, a compute
    /// overwrites all the first left, so one stands for both.
    fn reset_on(&mut self, t: &Target) {
        self.vel = Velocity::new(t);
        self.started = false;
        self.reset = false;
        self.compute(t);
    }

    fn compute(&mut self, t: &Target) {
        // Stage 1 (`0x1625D8`) with DEFAULT_3's smoothing: the way the
        // rider goes, flat (the forward's when both its x and y are within
        // 0.001; +X when that is too), and its side.
        let v = self.vel.step(t, &SMOOTH);
        let mut d = if v.x.abs() > 0.001 || v.y.abs() > 0.001 { v } else if t.forward.x.abs() < 0.001 && t.forward.y.abs() < 0.001 { Vec3::X } else { t.forward };
        d.z = 0.0;
        let side = Vec3::Z.cross(d);
        let d = d.normalize();
        let side = side.normalize();
        let mut look = t.hips;
        if self.started {
            look = self.last_look * 0.64 + look * 0.36;
        }
        self.look = look;
        self.last_look = look;
        let r = 385.918_4;
        let mut eye = look + d * (self.angle.cos() * r) + side * (self.angle.sin() * r) + Vec3::Z * 53.241_573;
        if self.started {
            eye = look - (self.last_off * 0.97 + (look - eye) * 0.029_999_971);
        }
        self.eye = eye;
        self.started = true;
        self.last_off = look - eye;
    }

    pub fn step(&mut self, t: &Target) {
        if self.reset {
            self.reset_on(t);
        }
        self.compute(t);
        self.reset = sanity(&mut self.eye, &mut self.look, t);
    }
}

/// The Manual camera's yaw, pitch and distance (`0x4A0BFC`, `0x4A0C00`,
/// `0x4A0C04`): globals, 0, 0 and 220 cm from start-up, shared by every
/// Manual camera and never reset.
static MANUAL: std::sync::Mutex<[f32; 3]> = std::sync::Mutex::new([0.0, 0.0, 220.0]);

/// The Manual camera (id 0xB, `cam_manual_compute` `0x160528`, reset
/// `0x160748`): an orbit about the hips the player steers with the
/// chase manual camera's inputs ([`Target::sticks`]): the heading turns
/// the yaw by a|a| × 0.05 a tick (wrapped to 0–2π), the pitch the pitch by
/// b|b| × 0.05 (0 to 1.508, above the rider), the strafe scales the
/// distance by 1 − c|c| × 0.05 (150 to 850 cm). No pitch lag.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Manual {
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    vel: Velocity,
    reset: bool,
}

impl Manual {
    pub fn new(t: &Target) -> Self {
        let mut m = Manual { eye: Vec3::ZERO, look: Vec3::ZERO, fov: std::f32::consts::FRAC_PI_4, vel: Velocity::new(t), reset: false };
        m.reset_on(t);
        m
    }

    /// `cam_manual_reset` (`0x160748`): the chase reset (`0x166CD0`: a
    /// compute and the orientation, no lag), the travel direction (100,
    /// 100), a second compute: the globals turn by the sticks twice.
    fn reset_on(&mut self, t: &Target) {
        self.vel = Velocity::new(t);
        self.compute(t);
        self.compute(t);
    }

    fn compute(&mut self, t: &Target) {
        self.vel.step(t, &SMOOTH);
        let [a, b, c] = t.sticks;
        let mut g = MANUAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut yaw = g[0] + a * a.abs() * 0.05;
        if yaw > 6.283_185_5 {
            yaw -= 6.283_185_5;
        } else if yaw < 0.0 {
            yaw += 6.283_185_5;
        }
        let pitch = g[1] + b * b.abs() * 0.05;
        let pitch = if pitch >= 0.0 { pitch.min(1.507_964_5) } else { 0.0 };
        // `cam_dir_from_angles` (`0x166928`): +X turned by −pitch about Y,
        // then by −yaw about Z (row vectors): along the yaw, down by the
        // pitch.
        let dir = Vec3::new(pitch.cos() * yaw.cos(), pitch.cos() * yaw.sin(), -pitch.sin()).normalize();
        let dist = g[2] * (-c * (-c).abs() * 0.05 + 1.0);
        let dist = if dist >= 150.0 { dist.min(850.0) } else { 150.0 };
        *g = [yaw, pitch, dist];
        self.look = t.hips;
        self.eye = self.look - dir * dist;
    }

    pub fn step(&mut self, t: &Target) {
        if self.reset {
            self.reset_on(t);
        }
        self.compute(t);
        self.reset = sanity(&mut self.eye, &mut self.look, t);
    }
}

/// The Bounded camera (id 0x5B, `0x174200`): a replay trigger's bound
/// action (`docs/code/camera.md`, *The Bounded camera*). Each tick
/// (`cam_bounded_update`, `0x174270`) the look-at is the action's fixed
/// point (its flag) or the hips + the forward × the look ahead + Z × the
/// height, and the bound places the camera: a point bound on the point
/// (`0x176878`), a line bound projected onto the line through its two
/// placed points (`0x16FC28`, unclamped); the field of view the action's.
/// No pitch lag; the yaw and pitch only turn it toward the look-at.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Bounded {
    bound: Box<camtrig::Bound>,
    eye: Vec3,
    look: Vec3,
}

impl Bounded {
    /// Made and reset on the target (`cam_bounded_reset`, `0x174520`): the
    /// action's numbers copied, the base's reset ([`Self::stand_back`])
    /// places the camera and ends with the class's compute (slot `+0x28`
    /// through the algorithm's vtable at `+0x10`: `0x45C078`'s
    /// `cam_bounded_update` `0x174270`, read 2026-10-12), the look-at and
    /// the bound's placing (a line bound projects from the stand-back).
    fn new(bound: camtrig::Bound, t: &Target) -> Self {
        let mut b = Bounded { eye: Self::stand_back(&bound, t), look: Vec3::ZERO, bound: Box::new(bound) };
        b.step(t);
        b
    }

    /// The base's reset (`0x173358`, the algorithm's `+0x6C` the height,
    /// `+0x70` the distance, `+0x74` the look ahead, `+0x78` the action's
    /// `+0x1C`, `+0x58` 0.8 from the base's constructor `0x173278`): from
    /// the hips + Z × the height + the forward × the look ahead (whatever
    /// the action's fixed look-at), back the distance along the forward's
    /// heading (`atan` of y over x, a quarter turn either way with no x),
    /// pitched by the forward's rise × −0.8 − the action's `+0x1C` (°),
    /// each angle wrapped to a turn about 0.
    fn stand_back(b: &camtrig::Bound, t: &Target) -> Vec3 {
        use std::f32::consts::{FRAC_PI_2, PI};
        /// `gp−0x6418`, `gp−0x6414`: 1/2π and 2π.
        fn wrap(a: f32) -> f32 {
            a - (a * 0.159_154_94 + 0.5).floor() * 6.283_185_5
        }
        /// The quadrants as `0x173358` takes them: `atan(y / x)`, a half
        /// turn added (y above 0) or taken off for a negative x; with no x
        /// a quarter turn by y's sign, 0 with no y.
        fn angle(y: f32, x: f32) -> f32 {
            if x == 0.0 {
                return if y == 0.0 {
                    0.0
                } else if y < 0.0 {
                    -FRAC_PI_2
                } else {
                    FRAC_PI_2
                };
            }
            let a = ssx3_rider::fpu::atan(ssx3_rider::fpu::div(y, x));
            if x < 0.0 {
                if 0.0 < y { a + PI } else { a - PI }
            } else {
                a
            }
        }
        let f = t.forward;
        let look = t.hips + Vec3::Z * b.height + f * b.ahead;
        let yaw = wrap(angle(f.y, f.x));
        let h = (f.x * f.x + f.y * f.y).sqrt();
        let rise = angle(f.z, h);
        let pitch = wrap(rise * -0.8 + -b.pitch * DEG);
        look - dir_from_angles(yaw, -pitch) * b.distance
    }

    fn look_at(b: &camtrig::Bound, t: &Target) -> Vec3 {
        if b.fixed_look { Vec3::from(b.look) } else { t.hips + t.forward * b.ahead + Vec3::Z * b.height }
    }

    /// The bound object's `+0x34`.
    fn place(&mut self) {
        match &self.bound.shape {
            camtrig::BoundShape::Point(p) => self.eye = Vec3::from(*p),
            camtrig::BoundShape::Line { at, a, b } => {
                // Translated, turned about X by the second rotation, Y by
                // the third, Z by the first, scaled.
                let [rz, rx, ry] = at.rot;
                let m = glam::Mat4::from_translation(Vec3::from(at.pos)) * glam::Mat4::from_rotation_x(rx) * glam::Mat4::from_rotation_y(ry) * glam::Mat4::from_rotation_z(rz) * glam::Mat4::from_scale(Vec3::from(at.scale));
                let (a, b) = (m.transform_point3(Vec3::from(*a)), m.transform_point3(Vec3::from(*b)));
                let d = b - a;
                self.eye = a + d * ((self.eye - a).dot(d) / d.dot(d));
            }
            // The ellipse and box bounds aren't read; no trigger uses them
            // (`docs/code/camera.md`).
            _ => {}
        }
    }

    fn step(&mut self, t: &Target) {
        self.look = Self::look_at(&self.bound, t);
        self.place();
    }
}

/// An algorithm on the controller's stack, by the factory's id
/// (`cam_algo_create`, `0x15D0E8`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
enum Algo {
    Chase(Box<Chase>),
    Spoke(Spoke),
    PostRace(PostRace),
    Bounded(Bounded),
    Relative(Relative),
    Manual(Manual),
}

impl Algo {
    /// 1 and 0x3E are DEFAULT_4 (Far), 2 and 0x3C DEFAULT_2 (Near), 0x42
    /// SPOKE, 0xB Manual, 0x21–0x28 and 0x5E–0x61 Relative; 0 and most
    /// others DEFAULT_3 (Mid). The port has no other algorithm (Idle, Lazy,
    /// Direction, Look Back, Matrix, Spline…: only replay triggers ask for
    /// them), so they fall to DEFAULT_3 too.
    fn new(id: u32, t: &Target) -> Self {
        use std::f32::consts::{FRAC_PI_4, FRAC_PI_8};
        match id {
            0x42 => Algo::Spoke(Spoke::new(t)),
            0x0B => Algo::Manual(Manual::new(t)),
            0x21..=0x28 => Algo::Relative(Relative::new((id - 0x21) as f32 * FRAC_PI_4, t)),
            0x5E => Algo::Relative(Relative::new(-FRAC_PI_8, t)),
            0x5F => Algo::Relative(Relative::new(FRAC_PI_8, t)),
            0x60 => Algo::Relative(Relative::new(-2.356_194_5, t)),
            0x61 => Algo::Relative(Relative::new(2.356_194_5, t)),
            _ => Algo::Chase(Box::new(Chase::new(chase(id), t))),
        }
    }

    fn step(&mut self, t: &Target) {
        match self {
            Algo::Chase(c) => c.step(t),
            Algo::Spoke(s) => s.step(t),
            Algo::PostRace(p) => p.step(t),
            Algo::Bounded(b) => b.step(t),
            Algo::Relative(r) => r.step(t),
            Algo::Manual(m) => m.step(t),
        }
    }

    /// Reset on the rider's current state (slot `+0x20`,
    /// `cam_algo_rereset`): the lag's pitch kept.
    fn reset(&mut self, t: &Target) {
        *self = match self {
            Algo::Chase(c) => {
                c.reset(t);
                return;
            }
            Algo::Spoke(s) => {
                s.reset(t);
                return;
            }
            Algo::PostRace(p) => {
                p.reset(t);
                return;
            }
            Algo::Bounded(b) => Algo::Bounded(Bounded::new((*b.bound).clone(), t)),
            Algo::Relative(r) => {
                r.reset_on(t);
                return;
            }
            Algo::Manual(m) => {
                m.reset_on(t);
                return;
            }
        };
    }

    /// The near and far planes it asks for (the root class's: none of these
    /// sets its own).
    fn planes(&self) -> (f32, f32) {
        (ALGO_NEAR, ALGO_FAR)
    }

    /// The camera, its look-at and field of view.
    fn view(&self) -> (Vec3, Vec3, f32) {
        match self {
            Algo::Chase(c) => (c.eye, c.look, c.fov),
            Algo::Spoke(s) => (s.eye, s.look, s.fov),
            Algo::PostRace(p) => (p.eye, p.look, p.fov),
            Algo::Bounded(b) => (b.eye, b.look, b.bound.fov),
            Algo::Relative(r) => (r.eye, r.look, r.fov),
            Algo::Manual(m) => (m.eye, m.look, m.fov),
        }
    }
}

/// A list entry (`0x15C9F8`, 0x1C bytes): the algorithm, its weight, the
/// rate the top one blends in at, and the weight smoothstepped.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Entry {
    id: u32,
    algo: Algo,
    weight: f32,
    rate: f32,
    smooth: f32,
}

/// The chase controller (`0x161A18`; its tick `0x161C28`) and the camera
/// object's view of it (`0x15E6D8`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Camera {
    /// The camera the player chose (`+0x24`, the options' Near, Mid or Far).
    pub chosen: Params,
    /// The algorithms, the newest (top) first.
    entries: Vec<Entry>,
    /// `+0x30`: bit 0 a trigger's camera holds, bit 2 the stall's SPOKE.
    flags: u32,
    /// `+0x3C`: the stall's SPOKE asked for.
    stalled: bool,
    clearance: Clearance,
    shake: Shake,
    /// The blend: the camera, its look-at, the field of view (the horizontal
    /// half-angle; [`vertical_fov`]); and the camera as drawn, lifted clear
    /// of the ground.
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    pub view: Vec3,
    /// The near and far planes drawn with (cm): what the algorithms ask
    /// for, the far plane no farther than the WorldPainter's, both held to
    /// the set-up's (and the field of view to its).
    pub near: f32,
    pub far: f32,
    /// The camera object's set-up planes and its WorldPainter query.
    pub planes: Planes,
    painted: FarQuery,
    /// The script controller selected (`cam_object_select` 3).
    script: bool,
    /// The script camera's roll (radians) under the script controller, 0
    /// under the chase controller (its orientation from the yaw and pitch).
    pub roll: f32,
    /// `+0x28`: the camera a trigger last asked for, and its action
    /// (`+0x34`: a bound's), which the debug selector's 0x5D brings back.
    held: (u32, Option<camtrig::Bound>),
    /// `+0x2C`: the camera the debug selector last forced (the replay
    /// cameras, `cam_ctrl_debug_force`; 0x3D from `cam_ctrl_init`), in
    /// force while flag bit 1 is set.
    forced: u32,
    /// `+0x38`: how long a replay has shown another camera than the chosen
    /// under 0x5D (s).
    replay_time: f32,
}

/// A script camera's view as its algorithm computes it (`docs/code/nis.md`):
/// the camera, the look-at, the field of view (the horizontal half-angle),
/// the planes it asks for and its object's weight (`ScriptObjCam+0x18`);
/// its roll (radians, its jitter's added) and its jitter's offset of the
/// eye (cm), which its eye and quaternion take (`cam_scriptman_eye_quat`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScriptView {
    pub eye: Vec3,
    pub look: Vec3,
    pub fov: f32,
    pub near: f32,
    pub far: f32,
    pub weight: f32,
    pub roll: f32,
    pub jitter: Vec3,
}

impl Camera {
    /// One player's camera ([`ONE_PLAYER`]), on the camera chosen.
    pub fn new(chosen: Params, t: &Target) -> Self {
        let mut c = Camera {
            chosen,
            entries: Vec::new(),
            flags: 0,
            stalled: false,
            clearance: Clearance::default(),
            shake: Shake::default(),
            eye: Vec3::ZERO,
            look: Vec3::ZERO,
            fov: 0.0,
            view: Vec3::ZERO,
            near: 0.0,
            far: 0.0,
            planes: ONE_PLAYER,
            painted: FarQuery::default(),
            script: false,
            roll: 0.0,
            held: (0x3D, None),
            forced: 0x3D,
            replay_time: 0.0,
        };
        c.create(chosen.id, 1.0, t);
        c.blend();
        c.view = c.eye;
        c.clip(PAINTED_FAR);
        c
    }

    /// The next WorldPainter query snaps ([`FarQuery::restart`]).
    pub fn restart_painter(&mut self) {
        self.painted.restart();
    }

    /// The ids on the stack, top first.
    pub fn stack(&self) -> Vec<u32> {
        self.entries.iter().map(|e| e.id).collect()
    }

    /// The rider placed anew (`rider_place` → the controller's `0x15CD60`):
    /// every algorithm on the stack reset on the target (its lag's pitch
    /// kept), the stack and its weights kept; the camera object's view reset
    /// (the shake with it).
    pub fn reset(&mut self, t: &Target) {
        for e in &mut self.entries {
            e.algo.reset(t);
        }
        self.shake = Shake::default();
    }

    /// A shake asked of this camera for this tick (`cam_shake_ask`):
    /// `amp` of row `row`'s size, faded by `dist` where the row has a
    /// range; the strongest of the tick shakes. The race's tumbles along
    /// the ground ask row 4, the scripts' native 91 row 0.
    pub fn ask_shake(&mut self, amp: f32, dist: f32, row: usize) {
        if row < SHAKE.len() {
            self.shake.ask(amp, dist, row);
        }
    }

    /// A human player past the line (`rider_finish` → `cam_ctrl_post_race`,
    /// `0x1622C8`): the finish camera (POST_RACE_1) blends in over a second
    /// (0.016793445 a tick), unless a trigger's camera holds. `riders` is
    /// the race's count (the riders' manager `+0x78`).
    pub fn post_race(&mut self, t: &Target, riders: usize) {
        if self.flags & 1 == 0 {
            self.push(0x44, Algo::PostRace(PostRace::new(t, riders > 1)), 0.016793445);
        }
    }

    /// The finish's leave (`gamestate_finish_leave` → `cam_ctrl_recreate`,
    /// `0x162300`): the chosen camera (`+0x24`, which the finish's
    /// POST_RACE_1 leaves as it was) made at once (`cam_algo_create_now`),
    /// the stack replaced; the holds kept.
    pub fn recreate(&mut self, t: &Target) {
        self.create(self.chosen.id, 1.0, t);
    }

    /// The last script camera gone (`cam_script_deactivate`, `0x169348`):
    /// the chase controller selected again and restarted
    /// (`cam_ctrl_restart`, `0x1621E0`: the holds cleared, the chosen camera
    /// at once).
    pub fn restart(&mut self, t: &Target) {
        self.script = false;
        self.roll = 0.0;
        self.flags = 0;
        self.stalled = false;
        self.create(self.chosen.id, 1.0, t);
        self.blend();
        self.view = self.eye;
        self.clip(PAINTED_FAR);
    }

    /// A tick under the script controller (`cam_script_ctrl_update`,
    /// `0x1693D8`, and the camera object's update, `0x15E6D8`): `views` the
    /// script cameras on its list, newest first, each weighted by its
    /// object's weight smoothstepped. One is taken as it is; more are
    /// averaged by their smoothed weights (over 0.0001, a running average
    /// from the top); the field of view and planes by their plain weights;
    /// no ground clearance and no shake; then the planes as for the chase
    /// controller, the WorldPainter's far plane at the eye.
    pub fn script_step(&mut self, views: &[ScriptView], painter: Option<&painter::Painter>) {
        if views.is_empty() {
            return;
        }
        self.script = true;
        // One camera: its eye and quaternion as they are, the jitter's
        // offset moving the eye (the orientation from the yaw, pitch and
        // roll, so the look-at moves with it), the roll its own. More:
        // averaged, the orientation rebuilt from the eye and look-at with
        // no roll (`cam_object_update`).
        let (mut eye, mut look) = (views[0].eye + views[0].jitter, views[0].look + views[0].jitter);
        self.roll = views[0].roll;
        if views.len() > 1 {
            (eye, look, self.roll) = (views[0].eye, views[0].look, 0.0);
            let mut sum = 0.0;
            for v in views.iter().filter(|v| ease(v.weight) > 1e-4) {
                let w = ease(v.weight);
                sum += w;
                let f = w / sum;
                eye = v.eye * f + eye * (1.0 - f);
                look = v.look * f + look * (1.0 - f);
            }
        }
        let (mut fov, mut near, mut far, mut sum) = (0.0, 0.0, 0.0, 0.0);
        for v in views.iter().filter(|v| v.weight != 0.0) {
            sum += v.weight;
            let f = v.weight / sum;
            fov = v.fov * f + fov * (1.0 - f);
            near = v.near * f + near * (1.0 - f);
            far = v.far * f + far * (1.0 - f);
        }
        (self.eye, self.look, self.fov, self.near, self.far) = (eye, look, fov, near, far);
        self.view = eye;
        let painted = self.painted.at(painter, self.view.x, self.view.y);
        self.clip(painted);
    }

    /// Whether the script controller is selected.
    pub fn scripted(&self) -> bool {
        self.script
    }

    /// The options' camera changed (`0x161F60`): taken at once unless a
    /// trigger's or the stall's camera holds.
    pub fn choose(&mut self, chosen: Params, t: &Target) {
        self.chosen = chosen;
        if self.flags & 7 == 0 {
            self.create(chosen.id, 1.0, t);
        }
    }

    /// A camera asked for (`cam_ctrl_request`, `0x1620D0`), blending in at
    /// `rate` a tick (1: at once). 0x4C is the chosen camera, ending a
    /// trigger's hold; any other is held (`+0x28`, its action `+0x34`).
    /// Made unless the debug selector forced a camera other than 0x5D.
    pub fn request(&mut self, r: &Request, t: &Target) {
        let id = if r.id == 0x4C {
            self.flags &= !1;
            self.chosen.id
        } else {
            self.held = (r.id, r.bound.clone());
            self.flags |= 1;
            r.id
        };
        if self.flags & 2 == 0 || self.forced == 0x5D {
            let bound = if r.id == 0x4C { None } else { r.bound.clone() };
            self.create_with(id, bound, r.rate, t);
        }
    }

    /// `cam_ctrl_debug_force` (`0x162010`; the replay cameras,
    /// `game_start_replay` and `ReplayCycleCamera`): flag bit 1 and the id
    /// forced, made at once: 0x4C the chosen camera; 0x5D the game's own
    /// (the held trigger's camera, else SPOKE in a stall, else the chosen);
    /// else the id.
    pub fn debug_force(&mut self, id: u32, t: &Target) {
        let flags = self.flags;
        self.flags |= 2;
        match id {
            0x4C => {
                let chosen = self.chosen.id;
                self.create(chosen, 1.0, t);
                self.forced = chosen;
            }
            0x5D => {
                if flags & 1 == 0 {
                    let id = if flags & 4 == 0 { self.chosen.id } else { 0x42 };
                    self.create(id, 1.0, t);
                } else {
                    let (id, bound) = self.held.clone();
                    self.create_with(id, bound, 1.0, t);
                }
                self.forced = 0x5D;
            }
            _ => {
                self.create(id, 1.0, t);
                self.forced = id;
            }
        }
    }

    /// `cam_ctrl_debug_release` (`0x161FC0`; a play-back's end,
    /// `0x26EBC8`): flag bits 0 and 1 cleared, SPOKE (in a stall) or the
    /// chosen camera made at once.
    pub fn debug_release(&mut self, t: &Target) {
        let stalled = self.flags & 4 != 0;
        self.flags &= !3;
        let id = if stalled { 0x42 } else { self.chosen.id };
        self.create(id, 1.0, t);
    }

    /// `cam_ctrl_replay_restore` (`0x162140`, after a replay's seek): flag
    /// bit 0 cleared, the line of sight's first tick flagged, the forced
    /// camera (the chosen for 0x5D) made at once;
    /// the caller resets it on the target (the controller's `+0x24`).
    pub fn replay_restore(&mut self, t: &Target) {
        self.flags &= !1;
        // Player 1's line of sight starts afresh (`0x15DB30`: `+0x4A4`).
        self.clearance.los_first = true;
        let id = if self.forced == 0x5D { self.chosen.id } else { self.forced };
        self.create(id, 1.0, t);
        self.blend();
        self.view = self.eye;
    }

    /// `cam_ctrl_update`'s end (`0x161C28`), with the replay's state:
    /// while one plays (`playing`) under 0x5D with another camera than the
    /// chosen on top, after 10 s the chosen comes back at once (asked as a
    /// trigger asks); the count is cleared at the play-back's first tick
    /// (`at_start`), on the chosen, and outside a play-back.
    pub fn replay_time(&mut self, playing: bool, at_start: bool, t: &Target) {
        if !playing || at_start || self.forced != 0x5D {
            self.replay_time = 0.0;
            return;
        }
        if self.entries.first().is_some_and(|e| e.id == self.chosen.id) {
            self.replay_time = 0.0;
            return;
        }
        self.replay_time += 0.016_666_668;
        if self.replay_time > 10.0 {
            self.replay_time = 0.0;
            let chosen = self.chosen.id;
            self.request(&Request { id: chosen, rate: 1.0, bound: None }, t);
        }
    }

    /// The camera the debug selector forced, if in force.
    pub fn forced(&self) -> Option<u32> {
        (self.flags & 2 != 0).then_some(self.forced)
    }

    /// `cam_algo_create` and `0x161EC8`: a new algorithm on top, reset on
    /// the target; at once (rate 1) it replaces the stack, else it starts
    /// at weight 0.
    fn create(&mut self, id: u32, rate: f32, t: &Target) {
        self.create_with(id, None, rate, t);
    }

    /// [`Self::create`] with a trigger's action: the Bounded camera (0x5B)
    /// takes its bound (without one it falls to DEFAULT_3, as the factory's
    /// other ids the port hasn't).
    fn create_with(&mut self, id: u32, bound: Option<camtrig::Bound>, rate: f32, t: &Target) {
        let algo = match (id, bound) {
            (0x5B, Some(b)) => Algo::Bounded(Bounded::new(b, t)),
            _ => Algo::new(id, t),
        };
        self.push(id, algo, rate);
    }

    fn push(&mut self, id: u32, algo: Algo, rate: f32) {
        let rate = if self.entries.is_empty() { 1.0 } else { rate };
        if rate == 1.0 {
            self.entries.clear();
        }
        let weight = if rate == 1.0 { 1.0 } else { 0.0 };
        self.entries.insert(0, Entry { id, algo, weight, rate, smooth: ease(weight) });
    }

    /// A tick: the controller (`0x161B20`, `0x161C28`), the blend, the
    /// ground clearance and the shake, then the planes, with `painter` the
    /// WorldPainter of gp+0x788 ([`PainterLocation`]); the shake
    /// draws from `rand_clock` (`clock`).
    pub fn step(&mut self, t: &Target, world: &CollisionWorld, painter: Option<&painter::Painter>, clock: &mut Rand) {
        // `0x161B20`: a stall's arc brings in SPOKE over 0.83 s; once faster
        // than 35 km/h the chosen camera comes back over 2.5 s.
        if !self.stalled {
            if t.mode == Mode::Arc {
                self.stalled = true;
                self.flags |= 4;
                if self.flags & 3 == 0 {
                    self.create(0x42, 1.2 / 60.0, t);
                }
            }
        } else if t.vel.length() * 0.036 > 35.0 {
            self.stalled = false;
            self.flags &= !4;
            if self.flags & 3 == 0 {
                self.create(self.chosen.id, 0.4 / 60.0, t);
            }
        }

        // `0x161C28`: the top one ticks and its weight rises to 1 at its
        // rate; the others' fall at that rate, each ticking while it has
        // weight and dropped at 0.
        let top = &mut self.entries[0];
        top.algo.step(t);
        let r = top.rate;
        top.weight = if top.weight > 1.0 + r {
            top.weight - r
        } else if top.weight < 1.0 - r {
            top.weight + r
        } else {
            1.0
        };
        top.smooth = ease(top.weight);
        let mut i = 1;
        while i < self.entries.len() {
            let e = &mut self.entries[i];
            e.weight = if e.weight > r {
                e.weight - r
            } else if e.weight < -r {
                e.weight + r
            } else {
                0.0
            };
            e.smooth = ease(e.weight);
            if e.weight > 0.0 && e.smooth > 0.0 {
                e.algo.step(t);
                i += 1;
            } else {
                self.entries.remove(i);
            }
        }
        self.blend();
        let los = self.flags & 2 != 0 && self.forced != 0x5D && self.forced != 0x3C;
        self.view = self.clearance.apply(self.eye, self.look, world, los);
        self.shake.step(t, self.view, &mut self.look, clock);
        // `fx_view_step` on the camera's queries at the eye, then `0x2EE0E0`.
        let painted = self.painted.at(painter, self.view.x, self.view.y);
        self.clip(painted);
    }

    /// `0x15E6D8`: the camera and look-at averaged by the smoothed weights
    /// (one entry's taken as it is); the field of view and the near and far
    /// planes by the weights, from 0, over the entries with any.
    fn blend(&mut self) {
        let (mut eye, mut look, _) = self.entries[0].algo.view();
        if self.entries.len() > 1 {
            let mut sum = 0.0;
            for e in self.entries.iter().filter(|e| e.smooth > 1e-4) {
                let (a, b, _) = e.algo.view();
                sum += e.smooth;
                let f = e.smooth / sum;
                eye = a * f + eye * (1.0 - f);
                look = b * f + look * (1.0 - f);
            }
        }
        let (mut fov, mut near, mut far, mut sum) = (0.0, 0.0, 0.0, 0.0);
        for e in self.entries.iter().filter(|e| e.weight != 0.0) {
            sum += e.weight;
            let f = e.weight / sum;
            let ((n, r), a) = (e.algo.planes(), e.algo.view().2);
            fov = a * f + fov * (1.0 - f);
            near = n * f + near * (1.0 - f);
            far = r * f + far * (1.0 - f);
        }
        (self.eye, self.look, self.fov, self.near, self.far) = (eye, look, fov, near, far);
    }

    /// `0x15E6D8`'s end: the far plane held between the set-up's near plane
    /// and the WorldPainter's `painted` (kept in gp+0xA90); then the field of
    /// view to [0, the set-up's], the near and far planes to the set-up's
    /// [near, far]. So no camera is wider than π/4, the near plane is 30 cm
    /// (the algorithms ask for 10), and the far plane at most 300 m, nearer
    /// where the WorldPainter says.
    fn clip(&mut self, painted: f32) {
        let p = self.planes;
        let held = |x: f32, lo: f32, hi: f32| if lo <= x { if x < hi { x } else { hi } } else { lo };
        let far = held(self.far, p.near, painted);
        self.fov = held(self.fov, 0.0, p.fov);
        self.near = held(self.near, p.near, p.far);
        self.far = held(far, p.near, p.far);
    }
}

/// The shake's rows (`cam_shake_rows_init`, `0x15E318`, into `0x4C4DE0`):
/// the period's base and spread (s), the size, and the distance over which
/// a request fades (cm; none below 0). Row 0 the scripts' (native 91), 1–3
/// the boost's by its level, 4 a tumble along the ground.
const SHAKE: [[f32; 4]; 5] = [[0.05, 0.01, 0.4, 20000.0], [0.02, 0.01366, 0.07, -1.0], [0.02, 0.01366, 0.08, -1.0], [0.02, 0.01366, 0.09, -1.0], [0.1, 0.03, 1.4, -1.0]];

/// The boost shake (`0x15E4D0`, started by `0x165720`, run by `0x1659A8`):
/// the look-at wanders, on each axis from one random offset to the next
/// over a random period (smoothstepped). The level (`+0x450`), shaking last
/// tick (`+0x2EC`), the fade after (`+0x2B4`), and per axis the period, the
/// offset aimed at and the one before, and the time (`+0x254`…`+0x280`; a
/// second, finer layer at `+0x284`… never advances its time, so it stays
/// at 0, though its offsets are drawn). Its random numbers are
/// `rand_clock`'s (`0x317518`), each the draw's low 23 bits as a fraction.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
struct Shake {
    level: usize,
    /// This tick's strongest request and whether any came (`+0x454`,
    /// `+0x458`); shaking last tick (`+0x45C`).
    strength: f32,
    asked: bool,
    was: bool,
    fade: f32,
    period: [f32; 3],
    target: [f32; 3],
    prev: [f32; 3],
    time: [f32; 3],
}

impl Shake {
    /// A random offset within ±`size` (± 1.6 `size` up and down).
    fn offset(axis: usize, size: f32, clock: &mut Rand) -> f32 {
        let s = if axis == 2 { size * 1.6 } else { size };
        -s + 2.0 * s * clock.range(0.0, 1.0)
    }

    /// A request (`cam_shake_ask`, `0x15E3D0`): `amp` × the row's size,
    /// faded to nothing from half the row's range to all of it at `dist`
    /// (rows with a range); the strongest of a tick takes the level.
    fn ask(&mut self, amp: f32, dist: f32, row: usize) {
        let range = SHAKE[row][3];
        let fade = if dist <= 0.0 || range <= 0.0 { 1.0 } else { (2.0 - 2.0 * dist / range).clamp(0.0, 1.0) };
        let strength = amp * fade * SHAKE[row][2];
        if self.strength < strength {
            (self.level, self.strength) = (row, strength);
        }
        self.asked = true;
    }

    /// A tick, after the ground clearance (`cam_boost_shake`, `0x15E4D0`):
    /// boosting past 0.1, a request at level 3 past 0.7, 2 past 0.4, else
    /// 1, by the speed (none at 60 km/h, all from 120 km/h); then the
    /// strongest of the tick's requests shakes, started on the first tick
    /// asked. The look-at moves 15 × the offset (or, at levels from 1, a
    /// tenth of the distance × it within 1.5 m); unasked it fades over 2 s.
    /// A start (`cam_shake_start`, `0x165720`) draws the three periods and
    /// the three offsets, then the finer layer's six, which stay unused.
    fn step(&mut self, t: &Target, eye: Vec3, look: &mut Vec3, clock: &mut Rand) {
        if t.boost > 0.1 {
            let f = ((t.vel.length() * 0.036 - 60.0) / 60.0).clamp(0.0, 1.0);
            let level = if t.boost > 0.7 {
                3
            } else if t.boost > 0.4 {
                2
            } else {
                1
            };
            self.ask(f, 0.0, level);
        }
        let (on, size) = (std::mem::take(&mut self.asked), std::mem::take(&mut self.strength));
        let [base, spread, _, _] = SHAKE[self.level];
        if on && !self.was {
            for i in 0..3 {
                self.period[i] = base + spread * clock.range(0.0, 1.0);
            }
            for i in 0..3 {
                self.target[i] = Shake::offset(i, size, clock);
            }
            for _ in 0..6 {
                clock.draw();
            }
            (self.prev, self.time, self.fade) = ([0.0; 3], [0.0; 3], 0.0);
        }
        if !on {
            if self.was {
                self.fade = 2.0;
            }
        } else {
            self.fade = 0.0;
        }
        self.was = on;
        if self.fade > 0.0 {
            self.fade = (self.fade - 1.0 / 60.0).max(0.0);
        }
        let k = if self.fade > 0.0 { self.fade * 0.5 } else { 1.0 };
        if !on && self.fade <= 0.0 {
            return;
        }
        let mut o = Vec3::ZERO;
        for i in 0..3 {
            self.time[i] += 1.0 / 60.0;
        }
        for i in 0..3 {
            if self.period[i] < self.time[i] {
                self.prev[i] = self.target[i];
                self.period[i] = base + spread * clock.range(0.0, 1.0);
                self.time[i] -= self.period[i];
                self.target[i] = Shake::offset(i, size, clock);
            }
            let w = if self.time[i] < 0.0 { 0.0 } else { ease((self.time[i] / self.period[i]).min(1.0)) };
            o[i] = w * self.target[i] + (1.0 - w) * self.prev[i];
        }
        let d = look.distance(eye);
        let s = if self.level >= 1 && d <= 150.0 { d * 0.1 } else { 15.0 };
        *look += o * (k * s);
    }
}

/// The camera object's ground clearance offset (`+0x460`), the last normal
/// met (`+0x470`) and the clearance query's patch cache (`+0x480`); the
/// line of sight's last camera (`+0x490`), whether it was blocked last tick
/// (`+0x4A0`) and its first tick (`+0x4A4`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Clearance {
    lift: f32,
    normal: Vec3,
    cache: PatchCache,
    los_eye: Vec3,
    los_blocked: bool,
    los_first: bool,
}

impl Default for Clearance {
    /// As `cam_object_new` (`0x15DCE0`) leaves it: no offset, the normal
    /// up, the line of sight's camera at the origin (`0x4FEB30`, the zero
    /// vector the rider code clears with), its first tick flagged.
    fn default() -> Self {
        Clearance { lift: 0.0, normal: Vec3::Z, cache: PatchCache::default(), los_eye: Vec3::ZERO, los_blocked: false, los_first: true }
    }
}

/// A camera object's segment query (`0x32DBC8`, type 2, its value 0.5)
/// through `world_query_pick` (`0x336318`): the hit whose fraction along
/// the segment is nearest one half (at equal distance an instance's over a
/// patch's, then the lower id), with that fraction.
fn camera_segment(world: &CollisionWorld, cache: &mut PatchCache, from: Vec3, to: Vec3) -> Option<(f32, Hit)> {
    let len = from.distance(to);
    if len <= 0.0 {
        return None;
    }
    let mut hits = Vec::new();
    world.world_segment_hits(cache, from, (to - from) / len, len, &mut hits);
    world.pick_nearest(hits, |h| h.t / len, |h| h.tri, 0.5).map(|h| (h.t / len, h))
}

impl Clearance {
    /// The camera object's ground clearance (`0x15EE70`): a vertical
    /// segment through the camera raised by the offset, p (±300 × s, 50 cm
    /// to the side away from the last normal met, s = 1 / max(0.05, the
    /// view's flatness)), its hit nearest p taken: a surface below p keeps
    /// it 50 × s above, a ceiling above 50 × s below; ground above p (the
    /// camera sunk in) lifts it out and a downward face below drops it
    /// through, each only when that is 150 cm or less. The offset decays by
    /// 0.97 a tick, and the camera keeps its distance to the look-at. Then,
    /// with `los` (the debug selector forcing a camera other than 0x5D and
    /// 0x3C: the replays' cycled cameras), the line of sight.
    fn apply(&mut self, eye: Vec3, look: Vec3, world: &CollisionWorld, los: bool) -> Vec3 {
        let p = eye + Vec3::Z * self.lift;
        let d = look - p;
        let (len, flat) = (d.length(), Vec3::new(d.x, d.y, 0.0).length());
        let keep = look.distance(eye);
        // 0/0 is NaN, which the game's max takes as 0.05, as Rust's does.
        let ratio = flat / (flat * flat + len * len).sqrt();
        let s = 1.0 / ratio.max(0.05);
        let (reach, clear) = (s * 300.0, s * 50.0);
        let side = d.cross(Vec3::Z);
        let sign = if self.normal.dot(side) > 0.0 { -1.0 } else { 1.0 };
        let off = side.normalize_or_zero() * (sign * 50.0);
        let (top, bottom) = (p + Vec3::Z * reach + off, p - Vec3::Z * reach + off);
        if let Some((t, hit)) = camera_segment(world, &mut self.cache, top, bottom).filter(|h| h.0 > 0.0) {
            let n = hit.outward;
            if t > 0.5 {
                let below = reach * (2.0 * t - 1.0);
                if n.z <= 0.0 {
                    let drop = below + clear;
                    self.lift -= if drop > 150.0 { 0.0 } else { drop };
                } else {
                    self.lift += (clear - below).max(0.0);
                }
            } else {
                let above = reach * (1.0 - 2.0 * t);
                if n.z > 0.0 {
                    let rise = above + clear;
                    self.lift += if rise > 150.0 { 0.0 } else { rise };
                } else {
                    self.lift -= (clear - above).max(0.0);
                }
            }
            self.normal = n;
        }
        let lifted = eye + Vec3::Z * self.lift;
        let mut view = look - (look - lifted).normalize_or(Vec3::Z) * keep;
        self.lift *= 0.97;
        if los {
            view = self.line_of_sight(view, look, world);
        } else {
            self.los_blocked = false;
        }
        self.los_first = false;
        view
    }

    /// The line of sight (`0x15EE70`'s end): a segment from 100 cm over the
    /// look-at to the camera; blocked, the camera goes back to where it last
    /// stood (on the first tick 180 cm over and 180 along +X from the
    /// look-at), pushed 50 cm off the blocking face on the first blocked
    /// tick; within 2 cm of the look-at, or above it within 1 cm on both x
    /// and y, it stands 150 over and 100 along +X. The camera is kept for
    /// the next tick.
    fn line_of_sight(&mut self, mut view: Vec3, look: Vec3, world: &CollisionWorld) -> Vec3 {
        let from = look + Vec3::Z * 100.0;
        match camera_segment(world, &mut PatchCache::default(), from, view).filter(|h| h.0 > 0.0) {
            Some((_, hit)) => {
                view = if self.los_first { look + Vec3::Z * 180.0 + Vec3::X * 180.0 } else { self.los_eye };
                if !self.los_blocked {
                    view += hit.outward * 50.0;
                }
                self.los_blocked = true;
                let d = look - view;
                if d.length() < 2.0 || (d.x.abs() < 1.0 && d.y.abs() < 1.0) {
                    view = look + Vec3::Z * 150.0 + Vec3::X * 100.0;
                }
            }
            None => self.los_blocked = false,
        }
        self.los_eye = view;
        view
    }
}

/// A trigger's request: the camera's id (the controller's), the rate it
/// blends in at, and a bound action's numbers (the Bounded camera's).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub id: u32,
    pub rate: f32,
    pub bound: Option<camtrig::Bound>,
}

/// A trigger: its volume (the point taken into the volume's frame by
/// `to_unit` about `pos`: an ellipsoid's unit sphere, or a box's turn with
/// its half sizes `half`), the modes it's live in and its actions.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Trigger {
    id: u32,
    modes: u32,
    pos: Vec3,
    to_unit: Mat3,
    half: Option<Vec3>,
    /// Slot `+0x30` (`cam_volume_sphere_radius`, `cam_volume_box_radius`):
    /// the box the octree files it by, the position ± the largest scale
    /// (`0x173230`) on every axis.
    reach: f32,
    enter: Option<Request>,
    exit: Option<Request>,
}

/// The course's camera triggers for one player (ssb kind 17; the manager
/// at `0x4C5230`, tested each tick by `0x16D390`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Triggers {
    triggers: Vec<Trigger>,
    /// The modes live (`cam_triggers_set_modes`, `0x16CFB8`: the octree
    /// holds the triggers sharing a bit with it): 2 in play, 1 in replays.
    mask: u32,
    /// The triggers in the world's octree (type-4 entries on its third
    /// list), in the order they went in (each onto the head of its node's
    /// list), and the octree of them.
    filed: Vec<usize>,
    octree: TriggerTree,
    /// The world's one octree's roots, which every object the loader files
    /// grows ([`ssx3_fx::octree::world_roots`]; [`Self::with_roots`]): the
    /// triggers' nodes hang under them. None: the triggers' own.
    roots: Option<ssx3_fx::octree::Roots>,
    /// The triggers the rider is inside (indices), newest first (the list
    /// `cam_trig_inside_add` puts each on the head of), the ids entered in
    /// order (the stack) and the last pushed (`+0x1C`: count, last, ids).
    inside: Vec<usize>,
    stack: Vec<u32>,
    last: u32,
}

/// The octree of the triggers filed (made from [`Triggers`]' `filed`,
/// which it is compared by).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct TriggerTree(ssx3_fx::octree::Octree<usize>);

impl PartialEq for TriggerTree {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A switch action's id in the controller's numbering (`0x16E248`).
fn switch_id(raw: u32) -> u32 {
    match raw {
        1 => 2,
        2 => 1,
        3 => 4,
        4 => 7,
        7 => 3,
        9 => 10,
        10 => 9,
        0x21 => 0x29,
        0x22..=0x29 => raw - 1,
        0x2A => 0x4C,
        0x2C..=0x4B => raw - 2,
        0 | 5 | 6 | 8 | 0xB..=0x20 => raw,
        _ => 0,
    }
}

/// What an action asks of the controller (`0x16E248`): a switch its mapped
/// id, the Bounded camera 0x5B, the Spline camera 0x5C; over the action's
/// time (1/time/60 a tick; at once for 0).
fn request(a: &camtrig::Action) -> Option<Request> {
    let rate = |time: f32| if time == 0.0 { 1.0 } else { 1.0 / time / 60.0 };
    match a {
        camtrig::Action::Switch { time, id } => Some(Request { id: switch_id(*id), rate: rate(*time), bound: None }),
        camtrig::Action::Bound(b) => Some(Request { id: 0x5B, rate: rate(b.time), bound: Some(b.clone()) }),
        camtrig::Action::Spline { values, .. } => Some(Request { id: 0x5C, rate: rate(values[0]), bound: None }),
        camtrig::Action::None => None,
    }
}

impl Triggers {
    /// The triggers live in `modes` (`0x16CFB8`: bit 0 replays, bit 1
    /// play, the mask the camera's set-up `0x15DBC8` passes; the others
    /// kept for [`Self::set_modes`]).
    pub fn new(block: &camtrig::Triggers, modes: u32) -> Self {
        let triggers = block
            .triggers
            .iter()
            .filter(|t| t.modes & 3 != 0)
            .map(|t| {
                let at = &t.volume.at;
                let [rz, rx, ry] = at.rot;
                let (to_unit, half) = match t.volume.shape {
                    // `0x1722E8`: (p − pos) turned by the rotations, Z by
                    // the first, Y by the third, X by the second, and
                    // divided by the scale; inside within the unit sphere.
                    camtrig::Shape::Sphere => {
                        let turn = Mat3::from_rotation_z(rz) * Mat3::from_rotation_y(ry) * Mat3::from_rotation_x(rx);
                        (Mat3::from_diagonal(Vec3::ONE / Vec3::from(at.scale)) * turn, None)
                    }
                    // `cam_volume_box_contains` (`0x172968`): (p − pos)
                    // turned by the second rotation about X, then the
                    // first about Z (the third unused); inside within the
                    // scale on every axis, either side, edges included.
                    camtrig::Shape::Box => (Mat3::from_rotation_x(rx) * Mat3::from_rotation_z(rz), Some(Vec3::from(at.scale))),
                };
                let reach = at.scale[1].max(at.scale[0]).max(at.scale[2]);
                Trigger { id: t.id, modes: t.modes, pos: Vec3::from(at.pos), to_unit, half, reach, enter: request(&t.enter), exit: request(&t.exit) }
            })
            .collect();
        let mut t = Triggers { triggers, mask: 0, filed: Vec::new(), octree: TriggerTree::default(), roots: None, inside: Vec::new(), stack: Vec::new(), last: 0 };
        t.set_modes(modes);
        t
    }

    /// Filed under the world's one octree's roots (the camera triggers are
    /// type-4 entries of it, `cam_triggers_set_modes`'s `octree_insert`):
    /// a walk takes the roots in their order and the nodes the other
    /// objects made, so the triggers it finds come in the order the world's
    /// tree gives them.
    pub fn with_roots(mut self, roots: ssx3_fx::octree::Roots) -> Self {
        self.set_roots(roots);
        self
    }

    /// [`Self::with_roots`] in place: the roots grown by a block streamed
    /// in since (the triggers live in the world's one octree, whose roots
    /// every block's filing grows).
    pub fn set_roots(&mut self, roots: ssx3_fx::octree::Roots) {
        self.roots = Some(roots);
        let mask = self.mask;
        self.set_modes(mask);
    }

    /// Whether none is live.
    pub fn is_empty(&self) -> bool {
        !self.triggers.iter().any(|t| t.modes & self.mask != 0)
    }

    /// `cam_triggers_set_modes` (`0x16CFB8`): in the block's order, a
    /// trigger sharing no bit with `mask` taken out of the octree
    /// (`octree_remove`), one sharing a bit and not in it put in
    /// (`octree_insert` by its box, [`ssx3_fx::octree::Octree::insert`]);
    /// a player inside one taken out leaves it at the next test.
    pub fn set_modes(&mut self, mask: u32) {
        self.mask = mask;
        for i in 0..self.triggers.len() {
            let live = self.triggers[i].modes & mask != 0;
            match (live, self.filed.contains(&i)) {
                (false, true) => self.filed.retain(|&j| j != i),
                (true, false) => self.filed.push(i),
                _ => {}
            }
        }
        self.octree = TriggerTree(self.roots.as_ref().map_or_else(ssx3_fx::octree::Octree::default, ssx3_fx::octree::Octree::with_roots));
        for &i in &self.filed {
            let t = &self.triggers[i];
            self.octree.0.insert(t.pos - Vec3::splat(t.reach), t.pos + Vec3::splat(t.reach), i);
        }
    }

    /// The modes live.
    pub fn modes(&self) -> u32 {
        self.mask
    }

    /// A tick at the rider's position (`cam_trigger_test` `0x16D390`): the
    /// octree walked for the position (`octree_cell_test` on each root,
    /// `cam_octree_collect_partial`: a node's list newest first, then its
    /// children in the walkers' order, those whose cell grown by 0.2 holds
    /// the point; [`ssx3_fx::octree::Octree::near`]), each trigger whose
    /// volume holds the position found again or put on the head of the
    /// inside list. Then, down the list, for each trigger left its id
    /// comes off the stack; with others still entered, the newest one's
    /// enter action applies again (unless it was the last pushed), with
    /// none the trigger's exit action. Then, down the list, each trigger
    /// entered goes on the stack and applies its enter action.
    pub fn step(&mut self, pos: Vec3) -> Vec<Request> {
        let holds = |t: &Trigger| {
            let q = t.to_unit * (pos - t.pos);
            match t.half {
                None => q.length_squared() <= 1.0,
                Some(h) => q.abs().cmple(h).all(),
            }
        };
        let found: Vec<usize> = self.octree.0.near(pos, pos).into_iter().copied().filter(|&i| holds(&self.triggers[i])).collect();
        let mut now: Vec<usize> = Vec::new();
        for i in found {
            if !now.contains(&i) {
                now.push(i);
            }
        }
        let mut out = Vec::new();
        let left: Vec<usize> = self.inside.iter().copied().filter(|i| !now.contains(i)).collect();
        for i in left {
            let id = self.triggers[i].id;
            if let Some(k) = self.stack.iter().position(|&x| x == id) {
                self.stack.remove(k);
            }
            match self.stack.last() {
                Some(&top) if top != self.last => {
                    if let Some(t) = self.inside.iter().map(|&j| &self.triggers[j]).find(|t| t.id == top) {
                        out.extend(t.enter.clone());
                    }
                }
                Some(_) => {}
                None => out.extend(self.triggers[i].exit.clone()),
            }
            self.inside.retain(|&j| j != i);
        }
        let new: Vec<usize> = now.iter().copied().filter(|i| !self.inside.contains(i)).collect();
        for &i in &new {
            self.inside.insert(0, i);
        }
        for i in new.into_iter().rev() {
            let t = &self.triggers[i];
            self.stack.push(t.id);
            self.last = t.id;
            out.extend(t.enter.clone());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_rider::collide::Builder;

    fn flat_world() -> CollisionWorld {
        let mut b = Builder::default();
        let h = 100_000.0;
        b.add_mesh(&[Vec3::new(-h, -h, 0.0), Vec3::new(h, -h, 0.0), Vec3::new(h, h, 0.0), Vec3::new(-h, h, 0.0)], None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b.build(4000.0)
    }

    fn riding(at: Vec3, speed: f32) -> Target {
        Target { hips: at + Vec3::Z * 90.0, root: at, vel: Vec3::X * speed, forward: Vec3::X, prev_normal: Vec3::Z, mode: Mode::Ground, boost: 0.0, crouch: 0.0, surface: 0, section: 0, tangent: Vec3::ZERO, landing: None, flight_time: 0.0, landing_angle: 0.0, kick: 0.0, launch: Vec3::X, sticks: [0.0; 3] }
    }

    fn ride(t: &mut Target, c: &mut Camera, w: &CollisionWorld, ticks: usize) {
        for _ in 0..ticks {
            t.hips += t.vel / 60.0;
            t.root += t.vel / 60.0;
            c.step(t, w, None, &mut Rand::default());
        }
    }

    /// gp+0x788: 0 at boot; a patch under your rider sets it, anything else
    /// leaves it; while a NIS plays the event's location comes in, but your
    /// rider's patch wins over it.
    #[test]
    fn the_painter_location_follows_the_patches_under_you() {
        let mut p = PainterLocation::default();
        assert_eq!(p.location, 0);
        p.step(None, None);
        assert_eq!(p.location, 0);
        p.step(None, Some(8));
        assert_eq!(p.location, 8);
        // On an instance, a rail or in the air the ground instance is −1.
        p.step(None, None);
        assert_eq!(p.location, 8);
        p.step(Some(12), None);
        assert_eq!(p.location, 12);
        p.step(Some(12), Some(9));
        assert_eq!(p.location, 9);
    }

    #[test]
    fn behind_and_above_at_the_mid_distance() {
        let w = flat_world();
        let mut t = riding(Vec3::ZERO, 1000.0);
        let mut c = Camera::new(MID, &t);
        ride(&mut t, &mut c, &w, 600);
        let back = t.hips - c.eye;
        // 333 cm behind at 10 m/s (300.9 + 11.55 × 923^1.5 / 10⁴), 31 cm up
        // (the start's downward tilt still fading), looking 31 cm over the hips.
        assert!((back.x - 333.3).abs() < 2.0 && back.y.abs() < 1.0, "{back:?}");
        assert!((31.0..40.0).contains(&(c.eye.z - t.hips.z)), "{}", c.eye.z - t.hips.z);
        assert!((c.look.z - (t.hips.z + 31.1)).abs() < 1.0);
        assert!((c.fov - 0.753_9).abs() < 1e-3);
        assert!(c.view.z >= c.eye.z - 1e-3);
        // 86° across, 70° high.
        assert!((vertical_fov(c.fov).to_degrees() - 70.3).abs() < 0.2);
    }

    /// The fov the renderer keeps (`render_set_projection` stores its
    /// argument at the viewport slot's `+0x18`, `gfx+0x6D38` for slot 0),
    /// which `rider_lod` and so the spray read: the race camera's, one
    /// value through a race (read in PCSX2, 2026-10-15: 43.196° on one
    /// course, through boosts and big air), as no chase camera's fov has a
    /// speed or boost term.
    #[test]
    fn the_chase_fov_holds_through_boosts_and_air() {
        let w = flat_world();
        let mut t = riding(Vec3::ZERO, 3000.0);
        let mut c = Camera::new(MID, &t);
        ride(&mut t, &mut c, &w, 120);
        assert!((c.fov.to_degrees() - 43.196).abs() < 1e-3, "{}", c.fov.to_degrees());
        let held = c.fov;
        t.boost = 1.0;
        ride(&mut t, &mut c, &w, 120);
        t.mode = Mode::Air;
        ride(&mut t, &mut c, &w, 120);
        assert_eq!(c.fov, held);
        for p in [NEAR, MID, FAR] {
            assert_eq!((p.fov[0], p.fov[2]), (0.0, 1.0));
        }
    }

    #[test]
    fn faster_is_farther_and_lower() {
        let w = flat_world();
        let (mut slow, mut fast) = (riding(Vec3::ZERO, 1000.0), riding(Vec3::ZERO, 3000.0));
        let (mut a, mut b) = (Camera::new(MID, &slow), Camera::new(MID, &fast));
        ride(&mut slow, &mut a, &w, 600);
        ride(&mut fast, &mut b, &w, 600);
        let (da, db) = (slow.hips.x - a.eye.x, fast.hips.x - b.eye.x);
        assert!(db > da + 100.0, "{da} {db}");
        assert!(b.eye.z - fast.hips.z < a.eye.z - slow.hips.z, "lower at speed");
    }

    #[test]
    fn the_camera_keeps_clear_of_the_ground() {
        let w = flat_world();
        // Hips low over the snow: the plain eye would sit in the ground.
        let mut t = riding(Vec3::new(0.0, 0.0, -80.0), 3000.0);
        let mut c = Camera::new(FAR, &t);
        ride(&mut t, &mut c, &w, 300);
        assert!(c.view.z > 30.0, "{:?} {:?}", c.eye, c.view);
    }

    #[test]
    fn a_stall_brings_in_spoke_and_speed_takes_it_away() {
        let w = flat_world();
        let mut t = riding(Vec3::ZERO, 1000.0);
        let mut c = Camera::new(MID, &t);
        ride(&mut t, &mut c, &w, 60);
        // The arc: SPOKE on top, in fully after 50 ticks (1.2 / 60 a tick).
        t.mode = Mode::Arc;
        t.vel = Vec3::ZERO;
        t.tangent = Vec3::Y;
        c.step(&t, &w, None, &mut Rand::default());
        assert_eq!(c.stack(), [0x42, 0x3D]);
        for _ in 0..60 {
            c.step(&t, &w, None, &mut Rand::default());
        }
        assert_eq!(c.stack(), [0x42]);
        // SPOKE stands 250 cm back along the spot's tangent, 30 cm up
        // (turning 4% a tick), looking 37 cm over the rider's point: its
        // look-at on that line at the hips' depth, the pitch's lag gone.
        let p = t.root * 0.2 + t.hips * 0.8;
        let d = (p + Vec3::Z * 37.0 - c.eye).normalize();
        assert!((c.look - (c.eye + d * (t.hips - c.eye).dot(d))).length() < 0.5, "{:?}", c.look);
        assert!((c.fov - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
        // Off the spot and slow: it stays; past 35 km/h Mid returns over 2.5 s.
        t.mode = Mode::Ground;
        t.vel = Vec3::X * 900.0;
        ride(&mut t, &mut c, &w, 30);
        assert_eq!(c.stack(), [0x42]);
        t.vel = Vec3::X * 1000.0;
        ride(&mut t, &mut c, &w, 1);
        assert_eq!(c.stack(), [0x3D, 0x42]);
        ride(&mut t, &mut c, &w, 149);
        assert_eq!(c.stack(), [0x3D, 0x42]);
        ride(&mut t, &mut c, &w, 1);
        assert_eq!(c.stack(), [0x3D]);
    }

    #[test]
    fn replay_cameras_follow_the_bound_triggers() {
        let t = riding(Vec3::new(1000.0, 0.0, 0.0), 1000.0);
        let bound = camtrig::Bound { time: 0.0, distance: 400.0, fov: 0.3, height: 25.0, pitch: 0.0, ahead: 100.0, fixed_look: false, look: [0.0; 3], shape: camtrig::BoundShape::Point([0.0, 500.0, 300.0]) };
        let mut c = Camera::new(MID, &t);
        // Forced to the game's own (0x5D): with no trigger holding, the
        // chosen camera; a bound trigger's request then makes the Bounded
        // camera on its point, looking ahead of the hips.
        c.debug_force(0x5D, &t);
        assert_eq!((c.stack(), c.forced()), (vec![MID.id], Some(0x5D)));
        c.request(&Request { id: 0x5B, rate: 1.0, bound: Some(bound.clone()) }, &t);
        assert_eq!(c.stack(), vec![0x5B]);
        let (eye, look, fov) = c.entries[0].algo.view();
        assert_eq!((eye, look, fov), (Vec3::new(0.0, 500.0, 300.0), t.hips + Vec3::X * 100.0 + Vec3::Z * 25.0, 0.3));
        // Forced to Far, a trigger's request is held but not made; back to
        // 0x5D the held camera returns at once.
        c.debug_force(0x3E, &t);
        c.request(&Request { id: 0x5B, rate: 1.0, bound: Some(bound) }, &t);
        assert_eq!(c.stack(), vec![0x3E]);
        c.debug_force(0x5D, &t);
        assert_eq!(c.stack(), vec![0x5B]);
        // After 10 s on it in a play-back the chosen camera comes back.
        let n = (0..700).position(|_| {
            c.replay_time(true, false, &t);
            c.stack() == vec![MID.id]
        });
        assert_eq!(n.map(|n| n / 60), Some(9));
        // Released: the chosen, nothing forced.
        c.debug_release(&t);
        assert_eq!((c.stack(), c.forced()), (vec![MID.id], None));
    }

    #[test]
    fn a_bounded_camera_stands_back_pitched() {
        let t = riding(Vec3::new(1000.0, 0.0, 0.0), 1000.0);
        let bound = camtrig::Bound { time: 0.0, distance: 400.0, fov: 0.3, height: 25.0, pitch: 30.0, ahead: 100.0, fixed_look: false, look: [0.0; 3], shape: camtrig::BoundShape::Ellipse(camtrig::Transform { pos: [0.0; 3], scale: [1.0; 3], rot: [0.0; 3] }) };
        // Along +X, level: back 400 along the heading, raised by the
        // action's 30°.
        let look = t.hips + Vec3::Z * 25.0 + Vec3::X * 100.0;
        let eye = Bounded::stand_back(&bound, &t);
        let want = look - Vec3::new(400.0 * 30.0f32.to_radians().cos(), 0.0, -200.0);
        assert!((eye - want).length() < 0.01, "{eye} {want}");
        // Riding up a 45° slope the forward's rise × 0.8 raises it more
        // (riding down, less).
        let up = Target { forward: Vec3::new(1.0, 0.0, 1.0).normalize(), ..t };
        let eye = Bounded::stand_back(&bound, &up);
        let p = 30.0f32.to_radians() + 0.8 * std::f32::consts::FRAC_PI_4;
        let look = up.hips + Vec3::Z * 25.0 + up.forward * 100.0;
        assert!((eye - (look - Vec3::new(p.cos(), 0.0, -p.sin()) * 400.0)).length() < 0.01);
    }

    #[test]
    fn triggers_push_and_pop() {
        let pairs = |v: Vec<Request>| v.into_iter().map(|r| (r.id, r.rate)).collect::<Vec<_>>();
        use camtrig::{Action, Shape, Transform, Trigger as T, Triggers as B, Volume};
        let sphere = |x: f32, r: f32| Volume { shape: Shape::Sphere, at: Transform { pos: [x, 0.0, 0.0], rot: [0.0; 3], scale: [r; 3] } };
        let block = B {
            version: 7,
            value: 0.0,
            next_id: 3,
            triggers: vec![
                // A big one: Mid at once; a small one inside it: SPOKE over
                // 1 s, back to the chosen camera on leaving; one for replays.
                T { id: 0, modes: 2, volume: sphere(0.0, 1000.0), enter: Action::Switch { time: 0.0, id: 63 }, exit: Action::None },
                T { id: 1, modes: 2, volume: sphere(500.0, 200.0), enter: Action::Switch { time: 1.0, id: 68 }, exit: Action::Switch { time: 1.0, id: 42 } },
                T { id: 2, modes: 1, volume: sphere(0.0, 5000.0), enter: Action::Switch { time: 0.0, id: 4 }, exit: Action::None },
            ],
        };
        let mut tr = Triggers::new(&block, 2);
        assert_eq!(pairs(tr.step(Vec3::new(-2000.0, 0.0, 0.0))), []);
        assert_eq!(pairs(tr.step(Vec3::new(-900.0, 0.0, 0.0))), [(0x3D, 1.0)]);
        assert_eq!(pairs(tr.step(Vec3::new(450.0, 0.0, 0.0))), [(0x42, 1.0 / 60.0)]);
        // Out of the small one with the big one still entered: the big
        // one's action again.
        assert_eq!(pairs(tr.step(Vec3::new(800.0, 0.0, 0.0))), [(0x3D, 1.0)]);
        // Out of the last: its own exit action (none).
        assert_eq!(pairs(tr.step(Vec3::new(2000.0, 0.0, 0.0))), []);
        // Rotated ellipsoids: the first rotation turns about Z.
        let mut long = block.clone();
        long.triggers.truncate(1);
        long.triggers[0].volume.at.scale = [1000.0, 100.0, 100.0];
        long.triggers[0].volume.at.rot = [std::f32::consts::FRAC_PI_2, 0.0, 0.0];
        let mut tr = Triggers::new(&long, 2);
        assert_eq!(pairs(tr.step(Vec3::new(500.0, 0.0, 0.0))), []);
        assert_eq!(pairs(tr.step(Vec3::new(0.0, 500.0, 0.0))), [(0x3D, 1.0)]);
        // Two entered on one tick: found in the octree walk's order (the big
        // one first here), each put on the head of the
        // inside list, then applied down the list: the small one first,
        // the big one last (its action the one that stays).
        let mut tr = Triggers::new(&block, 2);
        assert_eq!(pairs(tr.step(Vec3::new(450.0, 0.0, 0.0))), [(0x42, 1.0 / 60.0), (0x3D, 1.0)]);
        assert_eq!(tr.stack, [1, 0]);
    }

    #[test]
    fn splines_pass_through_their_points() {
        let pts = [(0.0, 0.0), (0.5, 2.0), (1.5, -1.0), (2.0, 3.0)];
        for slopes in [None, Some((0.0, 0.0))] {
            let s = Spline::new(&pts, slopes);
            for (x, y) in pts {
                assert!((s.at(x) - y).abs() < 1e-4, "{slopes:?} {x}");
            }
        }
        // Clamped: flat at the ends.
        let s = Spline::new(&pts, Some((0.0, 0.0)));
        assert!((s.at(1e-3) - s.at(0.0)).abs() < 1e-3);
        // Natural: no curvature at the ends.
        let s = Spline::new(&pts, None);
        let curv = |x: f32| s.at(x + 1e-2) - 2.0 * s.at(x) + s.at(x - 1e-2);
        assert!(curv(1e-2).abs() < 2e-3, "{}", curv(1e-2));
    }

    /// Your rider leaves flat snow at 10 m/s with a kick: the camera's
    /// look-at dips below where it would be without one, then rises above.
    #[test]
    fn the_takeoff_bump_dips_then_rises() {
        let w = flat_world();
        let fly = |kick: f32| {
            let mut t = riding(Vec3::ZERO, 1000.0);
            let mut c = Camera::new(MID, &t);
            ride(&mut t, &mut c, &w, 60);
            t.mode = Mode::Air;
            t.kick = kick;
            let mut looks = Vec::new();
            for _ in 0..240 {
                t.hips += t.vel / 60.0;
                t.root += t.vel / 60.0;
                c.step(&t, &w, None, &mut Rand::default());
                looks.push(c.look.z);
            }
            looks
        };
        let (bumped, plain) = (fly(700.0), fly(0.0));
        let diff = |i: usize| bumped[i] - plain[i];
        assert!(diff(59) < -40.0, "{}", diff(59));
        assert!(diff(209) > 60.0, "{}", diff(209));
    }

    /// Up a wall and off it: the camera turns round the rider to its side,
    /// in the wall's plane and above, and comes back behind on the snow.
    #[test]
    fn the_quarter_pipe_pivot_swings_over() {
        let w = flat_world();
        let mut t = riding(Vec3::ZERO, 1000.0);
        let mut c = Camera::new(MID, &t);
        ride(&mut t, &mut c, &w, 60);
        assert!(c.eye.x < t.hips.x - 200.0);
        // Launched straight up off a wall facing −X.
        t.mode = Mode::Air;
        t.vel = Vec3::Z * 2500.0;
        t.prev_normal = Vec3::NEG_X;
        t.launch = Vec3::NEG_X;
        t.kick = 700.0;
        (t.landing, t.flight_time) = (Some(2.5), 2.5);
        for _ in 0..150 {
            c.step(&t, &w, None, &mut Rand::default());
        }
        let off = c.eye - t.hips;
        assert!(off.y.abs() > 150.0 && off.x.abs() < 150.0 && off.z > 0.0, "{off:?}");
        // Back on the snow riding +X: behind again after the 1.53 s back.
        (t.mode, t.vel, t.prev_normal, t.landing) = (Mode::Ground, Vec3::X * 1000.0, Vec3::Z, None);
        ride(&mut t, &mut c, &w, 120);
        assert!(c.eye.x < t.hips.x - 200.0, "{:?} {:?}", c.eye, t.hips);
    }

    /// Boosting at 150 km/h the look-at jitters by a centimetre or two.
    #[test]
    fn boosting_shakes_the_look_at() {
        let w = flat_world();
        let (mut a, mut b) = (riding(Vec3::ZERO, 4166.7), riding(Vec3::ZERO, 4166.7));
        a.boost = 1.0;
        let (mut ca, mut cb) = (Camera::new(MID, &a), Camera::new(MID, &b));
        let mut most: f32 = 0.0;
        for _ in 0..120 {
            ride(&mut a, &mut ca, &w, 1);
            ride(&mut b, &mut cb, &w, 1);
            // The boost moves the chase camera too: compare across.
            let (la, lb) = (ca.look - a.hips, cb.look - b.hips);
            most = most.max((la.y - lb.y).abs());
        }
        assert!(most > 0.1 && most <= 0.09 * 15.0 + 1e-3, "{most}");
    }

    /// The pitch trails: at most 6.65° when the view must tilt down, 16.14°
    /// up, a share of the way within those; the look-at on the lagged line
    /// at the hips' depth.
    #[test]
    fn the_pitch_lags() {
        let eye = Vec3::new(0.0, 0.0, 0.0);
        let at = |deg: f32| Vec3::new(deg.to_radians().cos(), 0.0, -deg.to_radians().sin()) * 300.0;
        let lag = |kept: f32, look: Vec3| {
            let (mut kept, hips) = (kept.to_radians(), look);
            let mut look = look;
            pitch_lag(&mut kept, eye, &mut look, hips);
            (kept.to_degrees(), look)
        };
        let (down, _) = lag(0.0, at(30.0));
        assert!((down - (30.0 - 6.654_887_7)).abs() < 1e-3, "{down}");
        let (up, _) = lag(30.0, at(0.0));
        assert!((up - 16.140_757).abs() < 1e-3, "{up}");
        let (small, _) = lag(0.0, at(2.0));
        assert!((small - 2.0 * (1.0 - 0.842_568_76)).abs() < 1e-4, "{small}");
        // The hips 30 cm under the look-at: the look-at on the lagged view
        // line, square to the hips from it.
        let hips = Vec3::new(300.0, 100.0, -30.0);
        let (mut kept, mut look) = (0.0, Vec3::new(300.0, 100.0, 0.0));
        pitch_lag(&mut kept, eye, &mut look, hips);
        let d = dir_from_angles(yaw_pitch(Vec3::new(3.0, 1.0, 0.0)).0, kept);
        assert!(((look - eye).normalize() - d).length() < 1e-5 && (hips - look).dot(d).abs() < 1e-2, "{look:?}");
        assert_eq!(yaw_pitch(Vec3::new(1.0, -1e-9, 0.0)).0, std::f32::consts::TAU);
    }

    /// A WorldPainter whose camera layer covers x, y in 0–32,767 cm with
    /// one record: a far plane at `far`, its rate `rate`.
    fn painted(far: f32, rate: f32) -> painter::Painter {
        let data = [rate.to_le_bytes(), far.to_le_bytes()].concat();
        let tree = painter::QuadTree { scale: 1.0, origin: [0.0, 0.0], root: 0, outside: -1, nodes: vec![[0, 0, 0, 0]] };
        let layer = painter::Layer { tree, records: vec![painter::Record { kind: 4, data: Some(data) }] };
        let mut layers = vec![None; 14];
        layers[painter::setting::CAMERA] = Some(layer);
        painter::Painter { version: 0x10, layers }
    }

    /// The near plane 30 cm (the algorithms ask for 10), the far 300 m
    /// unless the WorldPainter says less: its first query snaps, later ones
    /// blend by the rate's square, off its map it's 300 m again, and after
    /// a restart it snaps.
    #[test]
    fn the_planes_and_the_painters_far() {
        let w = flat_world();
        let mut t = riding(Vec3::new(1000.0, 1000.0, 0.0), 1000.0);
        let p = painted(20_000.0, -0.1);
        let mut c = Camera::new(MID, &t);
        c.step(&t, &w, Some(&p), &mut Rand::default());
        assert_eq!((c.near, c.far), (30.0, 20_000.0));
        ride(&mut t, &mut c, &w, 10);
        assert_eq!((c.near, c.far), (30.0, 30_000.0));
        c.step(&t, &w, Some(&p), &mut Rand::default());
        assert!((c.far - (30_000.0 - 10_000.0 * 0.01)).abs() < 0.01, "{}", c.far);
        c.restart_painter();
        c.step(&t, &w, Some(&p), &mut Rand::default());
        assert_eq!(c.far, 20_000.0);
        // Nothing past 300 m; a rate of 50 blends by 2500 until the camera
        // has gone 50 cm, then snaps.
        let mut c = Camera::new(MID, &t);
        c.step(&t, &w, Some(&painted(40_000.0, 0.0)), &mut Rand::default());
        assert_eq!(c.far, 30_000.0);
        let mut q = FarQuery::default();
        let snap = painted(25_000.0, 50.0);
        assert_eq!(q.at(Some(&snap), 100.0, 100.0), 25_000.0);
        assert_eq!(q.at(Some(&painted(20_000.0, 50.0)), 120.0, 100.0), 25_000.0 + (20_000.0 - 25_000.0) * 2500.0);
        assert_eq!(q.at(Some(&painted(20_000.0, 50.0)), 160.0, 100.0), 20_000.0);
        // SPOKE's π/4 is the widest; Mid is narrower.
        assert!(c.fov < ONE_PLAYER.fov && c.near == 30.0);
    }

    /// Both players start on Mid; the options' ids make their cameras.
    #[test]
    fn the_choice_starts_on_mid() {
        assert_eq!(Choices::default(), Choices([0x3D, 0x3D]));
        assert_eq!([0x3C, 0x3D, 0x3E, 1, 2, 0].map(|id| chase(id).id), [0x3C, 0x3D, 0x3E, 0x3E, 0x3C, 0x3D]);
    }

    #[test]
    fn switch_ids_map() {
        assert_eq!([0, 1, 4, 13, 32, 42, 53, 63, 68].map(switch_id), [0, 2, 7, 13, 32, 0x4C, 0x33, 0x3D, 0x42]);
    }
}
