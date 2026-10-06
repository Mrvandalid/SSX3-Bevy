//! The game's random numbers (`rand`, `0x317538`, its state at `0x4FEA30`;
//! `docs/code/system.md`, *Random numbers*): one generator for everything
//! that decides play (crashes and knocks, the AI's choices, rail glances,
//! anim variants, the scripts' `native_random`), never re-seeded after boot.
//! The riding code keeps it in its race and lends it to the scripts
//! (`Runtime::rand`).
//! The camera's shake, the crowd and other show draw from a second
//! generator seeded from the console's clock, which the port doesn't
//! reproduce.

/// The generator: six words, x0 … x5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rand {
    pub x: [u32; 6],
}

impl Default for Rand {
    /// The state at boot (`0x48D620`, copied in by the static constructor
    /// `0x320018`): `rand_seed(0)`.
    fn default() -> Self {
        Rand::seeded(0)
    }
}

impl Rand {
    /// `rand_seed` (`0x317680`): x0 = s + 0xF22D0E56, then each word the one
    /// before plus a constant.
    pub fn seeded(s: u32) -> Self {
        const STEPS: [u32; 5] = [0x9604_1893, 0x3DF3_B646, 0x40DD_E76D, 0x9732_7AE1, 0xD1A9_FBE7];
        let mut x = [s.wrapping_add(0xF22D_0E56); 6];
        for k in 1..6 {
            x[k] = x[k - 1].wrapping_add(STEPS[k - 1]);
        }
        Rand { x }
    }

    /// A draw (`rand_next`, `0x317730`): the words summed from x5 down with a
    /// carry, the game's carry test (a word whose other two terms add to
    /// exactly 2³² passes none), then a counter in x5 rippling up; returns x0.
    pub fn draw(&mut self) -> u32 {
        let x = self.x;
        let s4 = x[5].wrapping_add(x[4]);
        let c = u32::from(s4 < x[5]);
        let s3 = s4.wrapping_add(x[3]).wrapping_add(c);
        let c = u32::from(s3 < x[3]);
        let s2 = s3.wrapping_add(x[2]).wrapping_add(c);
        let c = u32::from(s2 < x[2]);
        let s1 = s2.wrapping_add(x[1]).wrapping_add(c);
        let c = u32::from(s1 < x[1]);
        let s0 = s1.wrapping_add(x[0]).wrapping_add(c);
        self.x[..5].copy_from_slice(&[s0, s1, s2, s3, s4]);
        for k in (0..6).rev() {
            self.x[k] = self.x[k].wrapping_add(1);
            if self.x[k] != 0 {
                break;
            }
        }
        self.x[0]
    }

    /// `rand_range(lo, hi)` (`0x317558`): the draw's low 23 bits as a float's
    /// mantissa in [1, 2), less 1, scaled into [lo, hi).
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        let f = f32::from_bits(0x3F80_0000 | (self.draw() & 0x7F_FFFF)) - 1.0;
        lo + (hi - lo) * f
    }

    /// `rand_around(c, r)` (`0x3175B8`): c + r × `rand_range(−1, 1)`.
    pub fn around(&mut self, c: f32, r: f32) -> f32 {
        c + r * self.range(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::Rand;

    #[test]
    fn the_boot_state_and_its_first_draws() {
        let mut r = Rand::default();
        assert_eq!(r.x, [0xF22D_0E56, 0x8831_26E9, 0xC624_DD2F, 0x0702_C49C, 0x9E35_3F7D, 0x6FDF_3B64]);
        // The transcription's test vector (to be checked against PCSX2
        // right after boot).
        assert_eq!([r.draw(), r.draw(), r.draw(), r.draw()], [0x559A_51ED, 0x274E_A7F5, 0xE827_F7E0, 0x76B6_5632]);
    }

    #[test]
    fn range_stays_inside() {
        let mut r = Rand::default();
        for _ in 0..1000 {
            let v = r.range(-1.0, 1.0);
            assert!((-1.0..1.0).contains(&v), "{v}");
        }
    }
}
