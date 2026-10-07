//! `DATA/WORLDS/IRR.DAT`: the named light sets models and riders are lit by
//! (`irradiance_load` `0x38A820`). Spec: `docs/code/render.md`, *Light sets*.
//!
//! A u32 count, then that many 8-byte names (NUL-padded), then that many
//! sets of ten RGBA float qwords. The loader copies the sets as they are, the
//! instances' real-time lighting copies one into the light set the kind-3
//! program evaluates (`rtl_instance_lights` `0x2F5128`), so each is the ten
//! coefficients of the quadratic in the normal ([`LightSet::colour`]), in
//! world axes (Z up), 1.0 meaning the GS's 0x80.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "irr.dat";

/// The ten coefficients, RGBA each: c₀, then x², y², z², xy, zx, yz, x, y, z.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightSet(pub [[f32; 4]; 10]);

#[derive(Debug, Clone)]
pub struct Irradiance {
    pub names: Vec<String>,
    pub sets: Vec<LightSet>,
}

impl Irradiance {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data, FORMAT);
        let count = r.u32_le()? as usize;
        if count > data.len() / 0xA8 {
            return Err(bad(FORMAT, format!("{count} sets cannot fit")));
        }
        let mut names = Vec::with_capacity(count);
        for _ in 0..count {
            let raw = r.array::<8>()?;
            let len = raw.iter().position(|&c| c == 0).unwrap_or(8);
            names.push(String::from_utf8_lossy(&raw[..len]).into_owned());
        }
        let mut sets = Vec::with_capacity(count);
        for _ in 0..count {
            let mut set = [[0.0; 4]; 10];
            for q in &mut set {
                for v in q.iter_mut() {
                    *v = r.f32_le()?;
                }
            }
            sets.push(LightSet(set));
        }
        Ok(Irradiance { names, sets })
    }

    /// A set by index, past the end the last (`irradiance_get` `0x38A748`).
    pub fn get(&self, index: usize) -> Option<&LightSet> {
        self.sets.get(index.min(self.sets.len().checked_sub(1)?))
    }

    /// A set's index by name, 0 when none has it (`irradiance_find`
    /// `0x38A7A0`, a `strcmp` against each name).
    pub fn find(&self, name: &str) -> usize {
        self.names.iter().position(|n| n == name).unwrap_or(0)
    }
}

impl LightSet {
    /// A vertex's colour from its normal `n` in the set's frame, as the
    /// kind-3 program's light routine (VU pair 279, after routine 1070 has
    /// scaled the set by 128) computes it: per channel
    /// `c₀ + c₁x² + c₂y² + c₃z² + c₄xy + c₅zx + c₆yz + c₇x + c₈y + c₉z`,
    /// summed in that order, clamped to 0–255 and truncated (`FTOI0`); the
    /// alpha is 128 (c₀'s w, set by 1070).
    pub fn colour(&self, n: [f32; 3]) -> [u8; 4] {
        let [x, y, z] = n;
        let terms = [1.0, x * x, y * y, z * z, x * y, z * x, y * z, x, y, z];
        let channel = |c: usize| {
            let sum = self.0.iter().zip(terms).fold(0.0f32, |acc, (q, t)| acc + q[c] * 128.0 * t);
            sum.clamp(0.0, 255.0) as u8
        };
        [channel(0), channel(1), channel(2), 128]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_sums_the_quadratic_in_the_routines_order() {
        let mut set = [[0.0; 4]; 10];
        set[0] = [0.5, 0.25, 0.0, 0.0];
        set[4] = [1.0, 0.0, 0.0, 0.0]; // xy
        set[9] = [0.0, 1.0, -1.0, 0.0]; // z
        let s = LightSet(set);
        assert_eq!(s.colour([0.0, 0.0, 1.0]), [64, 160, 0, 128]);
        assert_eq!(s.colour([0.5, 0.5, 0.0]), [96, 32, 0, 128]);
        // Truncated, not rounded.
        assert_eq!(s.colour([0.0, 0.0, 0.999]), [64, 159, 0, 128]);
        // Clamped at 255.
        assert_eq!(LightSet([[3.0, 0.0, 0.0, 0.0]; 10]).colour([0.0, 0.0, 0.0]), [255, 0, 0, 128]);
    }

    #[test]
    fn retail_sets() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).unwrap();
        let e = iso.find("DATA/WORLDS/IRR.DAT").unwrap().unwrap();
        let data = iso.read_range(&e, 0, e.size as usize).unwrap();
        let irr = Irradiance::parse(&data).unwrap();
        assert_eq!((irr.sets.len(), irr.names[0].as_str(), irr.find("BPBR1"), irr.find("nobody")), (45, "btopDK1", 3, 0));
        // Lit from above: the z term is the largest.
        assert!(irr.sets.iter().take(3).all(|s| s.0[9][2] > 0.0));
    }
}
