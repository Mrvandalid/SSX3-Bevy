//! The world's vis curtains (`.ssb` blocks of kind 11, 0xD0 bytes each, 167
//! on the disc): the occluders. Loading one hands the block itself to the
//! occluder manager (`GameModule+0x8C`, `0x242418`: linked through `+0xBC`
//! and `+0xC0`), and the view's draw picks the nearest two facing away from
//! the camera (`occluder_select` `0x242498`; `docs/code/render.md`,
//! *Occluders*). Read from the code: `+0x00` a sphere (the distance it is
//! sorted by is the eye's to its centre), `+0x10`–`+0x40` four corners
//! (w 1), `+0x50` its plane, `+0xA0`–`+0xB4` its box. `+0x60`–`+0x9C` are
//! zero on the disc: the four planes through the eye and its edges go there
//! when it is picked (`0x242888`).

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "vis curtain";

/// The record's size.
pub const SIZE: usize = 0xD0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curtain {
    /// `+0x00`: centre and radius (cm).
    pub sphere: [f32; 4],
    /// `+0x10`, `+0x20`, `+0x30`, `+0x40`: its corners in order round it.
    pub corners: [[f32; 3]; 4],
    /// `+0x50`: (n, d), the eye on its back when n · eye + d ≤ 0.
    pub plane: [f32; 4],
    /// `+0xA0`: its box (min, max).
    pub bounds: ([f32; 3], [f32; 3]),
}

pub fn parse(data: &[u8]) -> Result<Curtain> {
    if data.len() < SIZE {
        return Err(bad(FORMAT, format!("{} bytes", data.len())));
    }
    let mut r = Reader::new(data, FORMAT);
    let mut q = || -> Result<[f32; 4]> { Ok([r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?]) };
    let sphere = q()?;
    let mut corners = [[0.0; 3]; 4];
    for c in &mut corners {
        let v = q()?;
        *c = [v[0], v[1], v[2]];
    }
    let plane = q()?;
    r.seek(0xA0)?;
    let mut b = [0.0; 6];
    for x in &mut b {
        *x = r.f32_le()?;
    }
    Ok(Curtain { sphere, corners, plane, bounds: ([b[0], b[1], b[2]], [b[3], b[4], b[5]]) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curtain_reads_its_corners_plane_and_box() {
        let mut d = vec![0u8; SIZE];
        let words: [f32; 0x34] = std::array::from_fn(|k| k as f32);
        for (k, w) in words.iter().enumerate() {
            d[4 * k..4 * k + 4].copy_from_slice(&w.to_le_bytes());
        }
        let c = parse(&d).unwrap();
        assert_eq!(c.sphere, [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(c.corners[3], [16.0, 17.0, 18.0]);
        assert_eq!(c.plane, [20.0, 21.0, 22.0, 23.0]);
        assert_eq!(c.bounds, ([40.0, 41.0, 42.0], [43.0, 44.0, 45.0]));
    }
}
