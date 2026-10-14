//! The streams' way out (`docs/code/media-libs-2.md`, *The EE's software
//! mixer*; `docs/code/iop-sound.md`): a stream's voice is one of the EE's
//! software voices, its samples raised or lowered to the EE mix's 36 kHz by
//! the voice's resampler (`eemix_resample` `0x3CB090`: linear
//! interpolation on a 16.16 position), mixed in passes of 384, and the mix
//! raised to the SPU's 48 kHz by the IOP driver (`SNDIOP_ee36_iop24`:
//! three samples in, four out), held to 16 bits.

/// The EE mix's rate (`sound_library_config` `0x2A8AB8`: the config's
/// `+0x2A`, `[0x50A312]`).
pub const MIX_RATE: u32 = 36_000;

/// The pitch at which a voice plays at its own rate (4.12, `+0x8A`).
pub const PITCH: u32 = 0x1000;

/// The resampler's largest step (`eemix_voice_rate` `0x3C85D8`: 2.0).
pub const MAX_STEP: u32 = 0x2_0000;

/// A software voice's step through its samples per sample of the mix, in
/// 16.16 (`voice_apply_rate` `0x3C2130`): its rate × 4096 / the mix's
/// rate, truncated, × its pitch (`+0x8A`: the record's detune and pitch,
/// 0x1000 for a stream's) >> 8, at most [`MAX_STEP`]. A 22,050 Hz line
/// steps 40,128 (0.6123 for 0.6125), a 32 kHz song part 58,240.
pub fn step(rate: u32, pitch: u32) -> u32 {
    (((((rate & 0xFFFF) << 12) / MIX_RATE) * (pitch & 0xFFFF)) >> 8).min(MAX_STEP)
}

/// The step as a fraction of a sample (exact: a multiple of 2⁻¹⁶).
pub fn step_frames(rate: u32, pitch: u32) -> f64 {
    f64::from(step(rate, pitch)) / 65536.0
}

/// `eemix_resample`'s output at a position (16.16 kept as frames, its
/// fraction a multiple of 2⁻¹⁶): the sample there and the next blended by
/// the fraction (`x + (y − x) × f`, the VU0's order).
pub fn lerp(x: f32, y: f32, pos: f64) -> f32 {
    let f = (pos.fract() * 65536.0) as u32 as f32 * f32::from_bits(0x3780_0000);
    (y - x) * f + x
}

/// The EE mix's sample handed to the driver: its float (the decoders'
/// 16-bit scale) held to 16 bits by the channel's output object. The port's
/// samples are −1..1, so × 32,768 and truncated.
fn to_i16(s: f32) -> i32 {
    ((s * 32768.0) as i32).clamp(-32768, 32767)
}

/// The IOP driver's raise from 36 to 48 kHz (`SNDIOP_ee36_iop24` `0x510C`),
/// for one stereo stream: each three of the EE's samples give four, at 0,
/// ¾, 1½ and 2¼ of a sample from the last one of the three before (carried
/// from group to group and pass to pass): x0, (x0 + 3x1)/4, (x1 + x2)/2,
/// (3x2 + x3)/4, held to 16 bits. A pass's 384 make its 512, so the groups
/// start with the passes (the output's frames 4k + 1, counted from 1).
#[derive(Debug, Clone, Default)]
pub struct Raise {
    carry: [i32; 2],
    out: [[i32; 2]; 4],
}

impl Raise {
    /// The output frame `frame` (counted from 1 on the voices' clock); at a
    /// group's first, its three samples are taken from `pull`.
    pub fn frame(&mut self, frame: u64, mut pull: impl FnMut() -> [f32; 2]) -> [f32; 2] {
        let k = (frame.wrapping_sub(1) % 4) as usize;
        if k == 0 {
            let x: [[i32; 2]; 3] = std::array::from_fn(|_| pull().map(to_i16));
            for (c, carry) in self.carry.iter_mut().enumerate() {
                let (x0, x1, x2, x3) = (*carry, x[0][c], x[1][c], x[2][c]);
                self.out[0][c] = x0;
                self.out[1][c] = (x0 + 3 * x1) >> 2;
                self.out[2][c] = (x1 + x2) >> 1;
                self.out[3][c] = (3 * x2 + x3) >> 2;
                *carry = x3;
            }
        }
        self.out[k].map(|s| s.clamp(-32768, 32767) as f32 / 32768.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_of_the_discs_rates() {
        assert_eq!(step(22_050, PITCH), 40_128);
        assert_eq!(step(32_000, PITCH), 58_240);
        assert_eq!(step(36_000, PITCH), 0x1_0000);
        assert_eq!(step(44_000, PITCH), 80_096);
        assert_eq!(step(48_000, 0x4000), MAX_STEP);
    }

    #[test]
    fn three_in_four_out() {
        let mut r = Raise::default();
        let mut src = [0.25f32, 0.5, 0.75, 0.0, 0.0, 0.0].into_iter();
        let out: Vec<f32> = (1..=8).map(|f| r.frame(f, || [src.next().unwrap(); 2])[0]).collect();
        let q = |s: i32| s as f32 / 32768.0;
        assert_eq!(out[..4], [q(0), q((3 * 8192) >> 2), q((8192 + 16384) >> 1), q((3 * 24576) >> 2)]);
        // The next group starts from the last carried.
        assert_eq!(out[4], q(24576));
        assert_eq!(out[5], q(24576 >> 2));
    }

    #[test]
    fn the_blend_is_the_vu0s() {
        assert_eq!(lerp(1.0, 3.0, 5.5), 2.0);
        assert_eq!(lerp(1.0, 3.0, 5.0), 1.0);
    }
}
