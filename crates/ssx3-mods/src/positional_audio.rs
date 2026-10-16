//! The `positional-audio` mod (`docs/mods.md`): the sounds the game places
//! in the world (every voice its 3D update positions: the riders' boards,
//! impacts and grunts, the world's emitters, the crowds' sequences, and the
//! riders' spoken lines) heard from their direction as today's audio does:
//! binaural for headphones through a head model ([`Placer::hrtf`]), or
//! panned across 5.1 or 7.1 speakers ([`Placer::speakers`]), instead of the
//! game's two-speaker sine/cosine pan. The direction is the game's (its
//! listener: the viewport's camera, a metre ahead and 25 cm up, `0x285658`,
//! and the azimuth it sends past its hysteresis plus the region's pan), the
//! level the game's (the voice's two SPU volumes, their power kept), and so
//! are the envelope, the pitch and the doppler. Optionally the distance's
//! falloff follows an inverse-distance law instead of the game's square
//! ([`physical_gain`]). Nothing here is read by a tick.
//!
//! The head model is analytic, so no measured data (and no licence) is
//! needed: a rigid sphere (Brown & Duda, *A structural model for binaural
//! sound synthesis*, 1998): each ear's delay round the head (Woodworth's)
//! and its head shadow (a one-pole, one-zero filter whose high-frequency
//! gain runs from +6 dB facing the source to −20 dB in its shadow), and a
//! gentle high cut for a source behind (the pinna's shadow), the cue that
//! tells front from back.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options.
pub const OPTIONS: [ModOption; 3] = [
    ModOption {
        key: "output",
        label: "Output",
        about: "Auto: the device's speakers if it has 5.1 or 7.1, else headphones. Headphones: binaural (a head model). 5.1 / 7.1: panned across the speakers (from the next start). Stereo: the game's pan.",
        unit: "",
        kind: OptionKind::Named(&["auto", "headphones", "5.1", "7.1", "stereo"]),
        default: 0.0,
    },
    ModOption {
        key: "hrtf_strength",
        label: "HRTF strength",
        about: "Headphones: how much of the head model is heard, the rest the game's stereo pan (0 the game's, 1 all binaural).",
        unit: "",
        kind: OptionKind::Range { min: 0.0, max: 1.0, step: 0.1 },
        default: 1.0,
    },
    ModOption {
        key: "distance",
        label: "Distance",
        about: "The game's: the level falls as the square of what is left of the sound's reach. Physical: as 1/distance from a sixth of its reach, ending where the game's ends.",
        unit: "",
        kind: OptionKind::Named(&["game", "physical"]),
        default: 0.0,
    },
];

/// The output a run asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Auto,
    Headphones,
    Surround51,
    Surround71,
    Stereo,
}

pub fn output(options: &Options) -> Output {
    match options.get(Mod::PositionalAudio, "output") as u32 {
        1 => Output::Headphones,
        2 => Output::Surround51,
        3 => Output::Surround71,
        4 => Output::Stereo,
        _ => Output::Auto,
    }
}

/// The distance model: the physical one instead of the game's.
pub fn physical(options: &Options) -> bool {
    options.get(Mod::PositionalAudio, "distance") == 1.0
}

/// The speakers' layouts (the channels in the order Windows' and most
/// devices' 5.1 and 7.1 take them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// FL, FR, FC, LFE, SL, SR.
    Surround51,
    /// FL, FR, FC, LFE, BL, BR, SL, SR.
    Surround71,
}

impl Layout {
    pub fn channels(self) -> usize {
        match self {
            Layout::Surround51 => 6,
            Layout::Surround71 => 8,
        }
    }

    /// Each speaker round the listener (degrees, 0 ahead, 90 right), in
    /// angle order, with its channel (the LFE none: it is left silent).
    fn ring(self) -> &'static [(f32, usize)] {
        match self {
            Layout::Surround51 => &[(-110.0, 4), (-30.0, 0), (0.0, 2), (30.0, 1), (110.0, 5)],
            Layout::Surround71 => &[(-150.0, 4), (-90.0, 6), (-30.0, 0), (0.0, 2), (30.0, 1), (90.0, 7), (150.0, 5)],
        }
    }
}

/// How the placed sounds are rendered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Render {
    /// The game's stereo pan (as with the mod off).
    Stereo,
    /// Binaural, `strength` of it (the rest the game's pan).
    Hrtf { strength: f32 },
    Speakers(Layout),
}

impl Render {
    /// The channels it needs.
    pub fn channels(self) -> usize {
        match self {
            Render::Speakers(l) => l.channels(),
            _ => 2,
        }
    }
}

/// The render for `options` on a device of `device` channels, an output
/// of `have` channels (the mixer's source, fixed as it starts): speakers
/// the output can't carry fall back to the head model.
pub fn render(options: &Options, device: usize, have: usize) -> Render {
    let hrtf = Render::Hrtf { strength: options.get(Mod::PositionalAudio, "hrtf_strength").clamp(0.0, 1.0) };
    let want = match output(options) {
        Output::Auto if device >= 8 => Render::Speakers(Layout::Surround71),
        Output::Auto if device >= 6 => Render::Speakers(Layout::Surround51),
        Output::Auto | Output::Headphones => hrtf,
        Output::Surround51 => Render::Speakers(Layout::Surround51),
        Output::Surround71 => Render::Speakers(Layout::Surround71),
        Output::Stereo => Render::Stereo,
    };
    if want.channels() > have { hrtf } else { want }
}

/// The output's channels to open for `options` on a device of `device`
/// channels: the speakers' when they're asked for (or found), else two.
pub fn channels(options: &Options, device: usize) -> usize {
    render(options, device, 8).channels().min(device.max(2))
}

/// The physical distance model's gain for a voice `near` m away (the
/// game's distance less half a metre) with a reach of `r` m: 1/distance
/// from a sixth of the reach (−6 dB a doubling), faded to nothing over its
/// last fifth so that it ends where the game's does.
pub fn physical_gain(near: f32, r: f32) -> f32 {
    if r <= 0.0 || near >= r {
        return 0.0;
    }
    let reference = r / 6.0;
    let law = if near <= reference { 1.0 } else { reference / near };
    let tail = ((r - near) / (0.2 * r)).min(1.0);
    law * tail
}

/// The head's radius (m) and the speed of sound (m/s).
const HEAD: f32 = 0.0875;
const SOUND: f32 = 343.0;
/// The ears' delay line (samples; the most a delay reaches is about 32 at
/// 48 kHz).
const LINE: usize = 64;
/// The head shadow's least high-frequency gain and the angle from the ear
/// where it falls (Brown & Duda's 0.1 and 150°).
const ALPHA_MIN: f32 = 0.1;
const THETA_MIN: f32 = 150.0 * std::f32::consts::PI / 180.0;
/// The smoothing of the delays, shadows and gains (a step's share a
/// sample: about 10 ms to settle), so a turn or a jump of the azimuth
/// glides.
const GLIDE: f32 = 0.002;

/// One placed sound's state for the head model or the speakers: fixed in
/// size, nothing allocated (the mixer's thread keeps one per voice).
#[derive(Debug, Clone)]
pub struct Placer {
    primed: bool,
    rate: f32,
    line: [f32; LINE],
    at: usize,
    /// The source behind's lowpass and its share.
    back_lp: f32,
    back: f32,
    /// Per ear (left, right): its delay (samples) and the shadow's alpha,
    /// gliding to their targets, and the filter's last input and output.
    delay: [f32; 2],
    alpha: [f32; 2],
    x1: [f32; 2],
    y1: [f32; 2],
    /// The speakers' gains, gliding.
    gains: [f32; 8],
    /// The azimuth the targets are for.
    az: Option<u16>,
    target_delay: [f32; 2],
    target_alpha: [f32; 2],
    target_back: f32,
    target_gains: [f32; 8],
}

impl Default for Placer {
    fn default() -> Self {
        Placer::new(48_000)
    }
}

/// Radians (−π, π] from the library's azimuth (0x10000 a turn, 0 ahead,
/// 0x4000 right).
pub fn radians(az: u16) -> f32 {
    (az as i16) as f32 * (std::f32::consts::PI / 32768.0)
}

/// An angle brought into (−π, π].
fn wrap(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let a = a.rem_euclid(TAU);
    if a > PI { a - TAU } else { a }
}

impl Placer {
    pub fn new(rate: u32) -> Self {
        Placer {
            primed: false,
            rate: rate as f32,
            line: [0.0; LINE],
            at: 0,
            back_lp: 0.0,
            back: 0.0,
            delay: [0.0; 2],
            alpha: [1.0; 2],
            x1: [0.0; 2],
            y1: [0.0; 2],
            gains: [0.0; 8],
            az: None,
            target_delay: [0.0; 2],
            target_alpha: [1.0; 2],
            target_back: 0.0,
            target_gains: [0.0; 8],
        }
    }

    /// The targets for azimuth `az` (made only when it changes).
    fn aim(&mut self, az: u16, layout: Option<Layout>) {
        if self.az == Some(az) {
            return;
        }
        self.az = Some(az);
        let theta = radians(az);
        // Each ear (left at −90°, right at +90°): the angle from it to the
        // source, its delay round the sphere and its shadow.
        let k = self.rate * HEAD / SOUND;
        for (e, ear) in [-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2].into_iter().enumerate() {
            let a = wrap(theta - ear).abs();
            let d = if a < std::f32::consts::FRAC_PI_2 { 1.0 - a.cos() } else { 1.0 + a - std::f32::consts::FRAC_PI_2 };
            self.target_delay[e] = k * d;
            self.target_alpha[e] = (1.0 + ALPHA_MIN / 2.0) + (1.0 - ALPHA_MIN / 2.0) * (a / THETA_MIN * std::f32::consts::PI).cos();
        }
        self.target_back = 0.5 * (-theta.cos()).max(0.0);
        if let Some(layout) = layout {
            self.target_gains = pan(layout, theta.to_degrees());
        }
        if !self.primed {
            self.primed = true;
            self.delay = self.target_delay;
            self.alpha = self.target_alpha;
            self.back = self.target_back;
            self.gains = self.target_gains;
        }
    }

    /// One sample of a source `x` (its amplitude: the game's level, its
    /// power over both of the game's sides) at azimuth `az`, through the
    /// head model for each ear: [left, right]. `strength` of it, the rest
    /// `game` (the game's own pair for the sample).
    pub fn hrtf(&mut self, x: f32, az: u16, strength: f32, game: [f32; 2]) -> [f32; 2] {
        self.aim(az, None);
        // A frontal source reaches each ear at the game's level for its
        // centre (each side √½ of the power).
        let x = x * std::f32::consts::FRAC_1_SQRT_2;
        // Behind: the highs dulled (a one-pole lowpass near 4 kHz).
        self.back += (self.target_back - self.back) * GLIDE;
        self.back_lp += (x - self.back_lp) * 0.41;
        let x = x - self.back * (x - self.back_lp);
        self.line[self.at] = x;
        let beta = 2.0 * SOUND / HEAD;
        let big_k = 2.0 * self.rate;
        let g = 1.0 / (beta + big_k);
        let a1 = (beta - big_k) * g;
        let mut out = [0.0; 2];
        for e in 0..2 {
            self.delay[e] += (self.target_delay[e] - self.delay[e]) * GLIDE;
            self.alpha[e] += (self.target_alpha[e] - self.alpha[e]) * GLIDE;
            // The delayed sample, read between two.
            let d = self.delay[e].clamp(0.0, (LINE - 2) as f32);
            let (i, f) = (d as usize, d.fract());
            let s0 = self.line[(self.at + LINE - i) % LINE];
            let s1 = self.line[(self.at + LINE - i - 1) % LINE];
            let s = s0 + (s1 - s0) * f;
            // The head's shadow: (α s + β) / (s + β), bilinear at the rate.
            let (b0, b1) = ((beta + self.alpha[e] * big_k) * g, (beta - self.alpha[e] * big_k) * g);
            let y = b0 * s + b1 * self.x1[e] - a1 * self.y1[e];
            self.x1[e] = s;
            self.y1[e] = y;
            out[e] = y * strength + game[e] * (1.0 - strength);
        }
        self.at = (self.at + 1) % LINE;
        out
    }

    /// One sample of a source `x` (its amplitude, as for [`Placer::hrtf`])
    /// at azimuth `az` panned across `layout`'s speakers, its power kept,
    /// added into `out` (by channel).
    pub fn speakers(&mut self, x: f32, az: u16, layout: Layout, out: &mut [f32; 8]) {
        self.aim(az, Some(layout));
        for (c, o) in out.iter_mut().enumerate().take(layout.channels()) {
            self.gains[c] += (self.target_gains[c] - self.gains[c]) * GLIDE;
            *o += x * self.gains[c];
        }
    }
}

/// The speakers' gains for a source at `deg` (0 ahead, 90 right): between
/// the two speakers round it, sine and cosine of where it lies between
/// them (their power summing to one), as the game pans between its two.
pub fn pan(layout: Layout, deg: f32) -> [f32; 8] {
    let ring = layout.ring();
    let mut g = [0.0; 8];
    let deg = wrap(deg.to_radians()).to_degrees();
    let n = ring.len();
    for k in 0..n {
        let (a, ca) = ring[k];
        let (b, cb) = ring[(k + 1) % n];
        // The arc from a to b, clockwise (the last across the back).
        let span = if k + 1 == n { b + 360.0 - a } else { b - a };
        let off = (deg - a).rem_euclid(360.0);
        if off <= span {
            let t = off / span * std::f32::consts::FRAC_PI_2;
            g[ca] = t.cos();
            g[cb] = t.sin();
            return g;
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    fn power(g: &[f32; 8]) -> f32 {
        g.iter().map(|x| x * x).sum()
    }

    /// The speakers' pan keeps the power, sits on a speaker at its angle
    /// and leaves the LFE silent.
    #[test]
    fn the_pan_keeps_the_power() {
        for layout in [Layout::Surround51, Layout::Surround71] {
            for d in (-180..=180).step_by(5) {
                let g = pan(layout, d as f32);
                assert!((power(&g) - 1.0).abs() < 1e-5, "{layout:?} {d}: {g:?}");
                assert_eq!(g[3], 0.0);
            }
            assert!((pan(layout, 0.0)[2] - 1.0).abs() < 1e-6);
            assert!((pan(layout, 30.0)[1] - 1.0).abs() < 1e-6);
            assert!((pan(layout, -30.0)[0] - 1.0).abs() < 1e-6);
        }
        assert!((pan(Layout::Surround71, 90.0)[7] - 1.0).abs() < 1e-6);
        assert!((pan(Layout::Surround51, 180.0)[4] - pan(Layout::Surround51, 180.0)[5]).abs() < 1e-5);
    }

    /// Steady tones' level at each ear.
    fn ears(az: u16, hz: f32) -> [f32; 2] {
        let mut p = Placer::new(48_000);
        let mut peak = [0f32; 2];
        for n in 0..48_000 {
            let x = (n as f32 * hz * std::f32::consts::TAU / 48_000.0).sin();
            let o = p.hrtf(x, az, 1.0, [0.0; 2]);
            if n > 24_000 {
                peak[0] = peak[0].max(o[0].abs());
                peak[1] = peak[1].max(o[1].abs());
            }
        }
        peak
    }

    /// Ahead both ears alike at the game's centre level; to the right the
    /// right ear louder in the highs (the shadow), the lows nearly alike;
    /// behind duller than ahead.
    #[test]
    fn the_head_shadows_the_far_ear() {
        let [l, r] = ears(0, 200.0);
        assert!((l - r).abs() < 1e-3 && (l - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.05, "{l} {r}");
        let [l, r] = ears(0x4000, 6000.0);
        assert!(r > 2.5 * l, "{l} {r}");
        let [l, r] = ears(0x4000, 200.0);
        assert!(r > l && r < 1.3 * l, "{l} {r}");
        let ahead = ears(0, 8000.0)[0];
        let behind = ears(0x8000, 8000.0)[0];
        assert!(behind < 0.8 * ahead, "{ahead} {behind}");
    }

    /// The far ear hears it later: a click to the right reaches the left
    /// ear about 0.65 ms after the right.
    #[test]
    fn the_far_ear_is_later() {
        let mut p = Placer::new(48_000);
        let (mut first_l, mut first_r) = (None, None);
        for n in 0..200 {
            let x = if n == 10 { 1.0 } else { 0.0 };
            let [l, r] = p.hrtf(x, 0x4000, 1.0, [0.0; 2]);
            if first_l.is_none() && l.abs() > 0.05 {
                first_l = Some(n);
            }
            if first_r.is_none() && r.abs() > 0.05 {
                first_r = Some(n);
            }
        }
        let gap = first_l.unwrap() - first_r.unwrap();
        assert!((28..=34).contains(&gap), "{gap}");
    }

    /// Strength 0 is the game's pair.
    #[test]
    fn no_strength_is_the_games_pan() {
        let mut p = Placer::new(48_000);
        assert_eq!(p.hrtf(0.5, 0x2000, 0.0, [0.1, 0.3]), [0.1, 0.3]);
    }

    #[test]
    fn the_physical_model_ends_where_the_games_does() {
        assert_eq!(physical_gain(0.0, 30.0), 1.0);
        assert_eq!(physical_gain(5.0, 30.0), 1.0);
        assert!((physical_gain(10.0, 30.0) - 0.5).abs() < 1e-6);
        assert_eq!(physical_gain(30.0, 30.0), 0.0);
        assert!(physical_gain(29.0, 30.0) < 0.1);
    }

    /// Auto takes the device's speakers, else the head model; speakers the
    /// output can't carry fall back to it.
    #[test]
    fn the_output_follows_the_device() {
        let mut o = Options::default();
        assert_eq!(render(&o, 2, 2), Render::Hrtf { strength: 1.0 });
        assert_eq!(render(&o, 6, 6), Render::Speakers(Layout::Surround51));
        assert_eq!(render(&o, 8, 8), Render::Speakers(Layout::Surround71));
        assert_eq!(render(&o, 8, 2), Render::Hrtf { strength: 1.0 });
        assert_eq!(channels(&o, 8), 8);
        assert_eq!(channels(&o, 2), 2);
        o.set_named(Mod::PositionalAudio, "output", "stereo").unwrap();
        assert_eq!(render(&o, 8, 8), Render::Stereo);
        o.set_named(Mod::PositionalAudio, "output", "7.1").unwrap();
        assert_eq!(channels(&o, 2), 2);
        assert_eq!(channels(&o, 8), 8);
    }
}
