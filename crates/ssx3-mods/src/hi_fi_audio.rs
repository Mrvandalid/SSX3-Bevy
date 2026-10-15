//! The `hi-fi-audio` mod (`docs/mods.md`): the game's sounds heard with
//! today's resampling and mixing. Every voice the port plays (the sound
//! chip's, stepping through its sample at its pitch) and every stream (the
//! music, the speech, a movie's audio: the EE's software voices) is
//! resampled straight to the output's rate through a windowed-sinc filter
//! ([`Kernel`]) instead of the linear interpolation the port reproduces,
//! and the streams skip the EE mix's 36 kHz and its 16-bit raise to 48 kHz:
//! the mix stays in floating point to the end, where a peak limiter
//! ([`Limiter`]) takes the place of the output's hard clip. The samples,
//! their volumes, envelopes and pitches, and every voice's timing (where it
//! is in its sample at each output frame) are the game's.

use crate::{Mod, ModOption, OptionKind, Options};

/// The mod's options: the filter's length.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "taps",
    label: "Quality",
    about: "The resampling filter's length in a source's samples: longer keeps more of the highs and lets less alias through, at more of the mixer thread's time.",
    unit: " taps",
    kind: OptionKind::Choice(&[16.0, 32.0, 64.0]),
    default: 32.0,
}];

/// The filter's length a run asks for.
pub fn taps(options: &Options) -> usize {
    options.get(Mod::HiFiAudio, "taps") as usize
}

/// The prototype's samples per unit of its argument (a source's sample).
const RES: usize = 512;

/// The most a source may be lowered by (its step past one sample a frame):
/// beyond, the filter's cutoff stays at a quarter of the source's band
/// (and the taps at four times the length).
pub const MAX_SCALE: f64 = 4.0;

/// The polyphase table's phases a source's sample (the weights between two
/// interpolated linearly).
const PHASES: usize = 256;

/// A windowed-sinc resampling filter of `taps` zero crossings (Kaiser
/// window). Kept twice: as a polyphase table (the `taps` weights at each of
/// [`PHASES`] fractions of a sample, each set normalised to sum to one),
/// which serves every source raised or kept (a step of one sample or less
/// a frame: the streams and nearly every voice); and as its right half
/// sampled finely, for a source lowered, whose cutoff the step lowers.
/// Built on the game's thread (it allocates), read by the mixer's.
#[derive(Debug, Clone)]
pub struct Kernel {
    taps: usize,
    half: f64,
    table: Vec<f32>,
    poly: Vec<f32>,
}

/// `Σ w[m] · x[m]`, eight lanes at a time (the sum reassociated so that it
/// vectorises).
fn dot(w: &[f32], x: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    for (w, x) in w.chunks_exact(8).zip(x.chunks_exact(8)) {
        for k in 0..8 {
            acc[k] += w[k] * x[k];
        }
    }
    let rest: f32 = w.chunks_exact(8).remainder().iter().zip(x.chunks_exact(8).remainder()).map(|(a, b)| a * b).sum();
    acc.iter().sum::<f32>() + rest
}

/// The zeroth modified Bessel function of the first kind (the Kaiser
/// window's), by its series.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0, 1.0, x * x / 4.0);
    for k in 1..64 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

impl Kernel {
    /// The filter of `taps` (16, 32, 64; any even count from 8 works). The
    /// Kaiser window's β grows with the length (5 at 16, 7 at 32, 9 at 64:
    /// stopbands of about 54, 72 and 90 dB), and the cutoff sits a quarter
    /// of the transition band below the source's Nyquist, so the images
    /// above it are cut while its highs are kept.
    pub fn new(taps: usize) -> Kernel {
        let taps = taps.clamp(8, 64) & !1;
        let half = taps as f64 / 2.0;
        let beta = 5.0 + 2.0 * (taps as f64 / 16.0).log2();
        // Kaiser's estimate of the transition band (in cycles a sample):
        // N = (A − 7.95) / (14.36 Δf), A from β.
        let atten = beta / 0.1102 + 8.7;
        let transition = (atten - 7.95) / (14.36 * taps as f64);
        let cutoff = 1.0 - transition / 2.0;
        let i0b = bessel_i0(beta);
        let proto = |x: f64| {
            let x = x.abs();
            if x >= half {
                return 0.0;
            }
            let t = std::f64::consts::PI * x * cutoff;
            let sinc = if x == 0.0 { 1.0 } else { t.sin() / t };
            let r = x / half;
            cutoff * sinc * bessel_i0(beta * (1.0 - r * r).sqrt()) / i0b
        };
        let table = (0..taps / 2 * RES + 2).map(|k| proto(k as f64 / RES as f64) as f32).collect();
        // Phase p: the position p / PHASES past a sample; tap m is the
        // sample m − (half − 1) from that sample.
        let mut poly = Vec::with_capacity((PHASES + 1) * taps);
        for p in 0..=PHASES {
            let f = p as f64 / PHASES as f64;
            let w: Vec<f64> = (0..taps).map(|m| proto(m as f64 - (half - 1.0) - f)).collect();
            let sum: f64 = w.iter().sum();
            poly.extend(w.iter().map(|x| (x / sum) as f32));
        }
        Kernel { taps, half, table, poly }
    }

    /// Its length in zero crossings.
    pub fn taps(&self) -> usize {
        self.taps
    }

    /// The prototype at `x` ≥ 0 (in a source's samples).
    fn proto(&self, x: f64) -> f32 {
        let p = x * RES as f64;
        let i = p as usize;
        if i + 1 >= self.table.len() {
            return 0.0;
        }
        let f = (p - i as f64) as f32;
        self.table[i] + (self.table[i + 1] - self.table[i]) * f
    }

    /// The source at position `pos` (in its samples) as heard by an output
    /// stepping `step` of them a sample: the taps around `pos` (`at(k)`,
    /// `C` channels; anything before the source's start or past its end
    /// should be 0) weighted by the filter, its cutoff lowered by the step
    /// when the source is lowered (`step` > 1) so that nothing above the
    /// output's Nyquist folds back; the weights normalised, so a constant
    /// passes unchanged at any phase. No allocation.
    pub fn sample<const C: usize>(&self, pos: f64, step: f64, at: impl Fn(isize) -> [f32; C]) -> [f32; C] {
        if step <= 1.0 {
            let (first, a, b, f) = self.phases(pos);
            let mut acc = [0.0f32; C];
            for (m, (wa, wb)) in a.iter().zip(b).enumerate() {
                let w = wa + (wb - wa) * f;
                let s = at(first + m as isize);
                for c in 0..C {
                    acc[c] += s[c] * w;
                }
            }
            return acc;
        }
        let scale = step.min(MAX_SCALE);
        let reach = self.half * scale;
        let fc = 1.0 / scale;
        let first = (pos - reach).floor() as isize + 1;
        let last = (pos + reach).ceil() as isize - 1;
        let (mut acc, mut sum) = ([0.0f32; C], 0.0f32);
        for k in first..=last {
            let w = self.proto((k as f64 - pos).abs() * fc);
            if w == 0.0 {
                continue;
            }
            let s = at(k);
            for c in 0..C {
                acc[c] += s[c] * w;
            }
            sum += w;
        }
        if sum.abs() < 1e-6 {
            return [0.0; C];
        }
        acc.map(|a| a / sum)
    }

    /// For a source raised or kept: the first tap, and the two phases'
    /// weights around `pos` with the blend between them.
    fn phases(&self, pos: f64) -> (isize, &[f32], &[f32], f32) {
        let i = pos.floor();
        let p = (pos - i) * PHASES as f64;
        let k = (p as usize).min(PHASES - 1);
        let t = self.taps;
        (i as isize - (t as isize / 2 - 1), &self.poly[k * t..(k + 1) * t], &self.poly[(k + 1) * t..(k + 2) * t], (p - k as f64) as f32)
    }

    /// [`Kernel::sample`] of a mono source's samples `data` when every tap
    /// falls inside it and the source is raised or kept (none otherwise:
    /// the caller then takes the general path): two dot products over the
    /// slice, blended.
    pub fn sample_mono(&self, pos: f64, step: f64, data: &[f32]) -> Option<f32> {
        if step > 1.0 || pos < 0.0 {
            return None;
        }
        let (first, a, b, f) = self.phases(pos);
        let first = usize::try_from(first).ok()?;
        let x = data.get(first..first + self.taps)?;
        let (sa, sb) = (dot(a, x), dot(b, x));
        Some(sa + (sb - sa) * f)
    }
}

/// A stereo-linked peak limiter at the mix's end: transparent below its
/// threshold (−0.5 dBFS), and above it the gain lowered at once to hold the
/// peak there, then let back up over about 100 ms, where the output would
/// otherwise clip hard. No allocation.
#[derive(Debug, Clone, Copy)]
pub struct Limiter {
    env: f32,
    release: f32,
}

impl Limiter {
    /// The level above which the limiter acts.
    pub const THRESHOLD: f32 = 0.944;

    /// One for an output at `rate` Hz.
    pub fn new(rate: u32) -> Limiter {
        Limiter { env: 0.0, release: (-1.0 / (0.1 * rate as f32)).exp() }
    }

    /// The next frame through it.
    pub fn frame(&mut self, [l, r]: [f32; 2]) -> [f32; 2] {
        let peak = l.abs().max(r.abs());
        self.env = peak.max(self.env * self.release);
        if self.env <= Self::THRESHOLD {
            return [l, r];
        }
        let g = Self::THRESHOLD / self.env;
        [l * g, r * g]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A constant passes unchanged at any phase and step, and the source's
    /// own samples come back at whole positions (to the table's precision).
    #[test]
    fn constants_pass_and_samples_return() {
        for taps in [16, 32, 64] {
            let k = Kernel::new(taps);
            for step in [0.5, 0.9, 1.0, 1.7, 3.0, 8.0] {
                for f in [0.0, 0.25, 0.5, 0.999] {
                    let [v] = k.sample(100.0 + f, step, |_| [0.7]);
                    assert!((v - 0.7).abs() < 1e-5, "{taps} {step} {f}: {v}");
                }
            }
            let src = |i: isize| [((i as f32) * 0.3).sin()];
            for i in 40..60 {
                let [v] = k.sample(i as f64, 0.5, src);
                assert!((v - src(i as isize)[0]).abs() < 0.02, "{taps} {i}: {v}");
            }
        }
    }

    /// The point of the mod: a tone near the source's Nyquist raised to
    /// 48 kHz leaves far less energy at its image (the mirror above the
    /// source's Nyquist) than linear interpolation does.
    #[test]
    fn images_are_cut() {
        let (src_rate, out_rate, tone) = (22_050.0f64, 48_000.0f64, 9_000.0f64);
        let step = src_rate / out_rate;
        let src = |i: isize| [if i < 0 { 0.0 } else { (2.0 * std::f64::consts::PI * tone * i as f64 / src_rate).sin() as f32 }];
        let n = 4800;
        let image = src_rate - tone;
        let energy_at = |out: &[f32], f: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (j, &s) in out.iter().enumerate() {
                let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * j as f64 / n as f64).cos();
                let a = 2.0 * std::f64::consts::PI * f * j as f64 / out_rate;
                re += f64::from(s) * w * a.cos();
                im += f64::from(s) * w * a.sin();
            }
            (re * re + im * im).sqrt()
        };
        let start = 200.0;
        let lin: Vec<f32> = (0..n)
            .map(|j| {
                let p = start + j as f64 * step;
                let (i, f) = (p.floor() as isize, p.fract() as f32);
                src(i)[0] * (1.0 - f) + src(i + 1)[0] * f
            })
            .collect();
        let k = Kernel::new(32);
        let fine: Vec<f32> = (0..n).map(|j| k.sample(start + j as f64 * step, step, src)[0]).collect();
        let [lin_db, fine_db] = [&lin, &fine].map(|o| 20.0 * (energy_at(o, image) / energy_at(o, tone)).log10());
        eprintln!("image: linear {lin_db:.1} dB, sinc {fine_db:.1} dB");
        assert!(lin_db > -30.0 && fine_db < -60.0, "image: linear {lin_db:.1} dB, sinc {fine_db:.1} dB");
    }

    #[test]
    fn the_limiter_holds_the_peak_and_passes_the_rest() {
        let mut l = Limiter::new(48_000);
        assert_eq!(l.frame([0.5, -0.9]), [0.5, -0.9]);
        let [a, b] = l.frame([1.5, -0.3]);
        assert!((a - Limiter::THRESHOLD).abs() < 1e-6 && b < 0.0 && b > -0.3);
        // Recovers within a second.
        let mut x = [0.0; 2];
        for _ in 0..48_000 {
            x = l.frame([0.5, 0.5]);
        }
        assert_eq!(x, [0.5, 0.5]);
    }

    /// The mono fast path is the general path's sum.
    #[test]
    fn the_fast_path_is_the_same() {
        let data: Vec<f32> = (0..400).map(|i| ((i as f32) * 0.37).sin()).collect();
        for taps in [16, 32, 64] {
            let k = Kernel::new(taps);
            for pos in [40.0, 100.3, 200.77, 333.999] {
                let [g] = k.sample(pos, 0.6, |j| [usize::try_from(j).ok().and_then(|j| data.get(j)).copied().unwrap_or(0.0)]);
                let f = k.sample_mono(pos, 0.6, &data).unwrap();
                assert!((g - f).abs() < 1e-5, "{taps} {pos}: {g} {f}");
            }
            assert!(k.sample_mono(2.0, 0.6, &data).is_none() && k.sample_mono(100.0, 1.5, &data).is_none());
        }
    }

    #[test]
    fn the_option_is_the_taps() {
        assert_eq!(taps(&Options::default()), 32);
        assert_eq!(Kernel::new(64).taps(), 64);
    }
}
