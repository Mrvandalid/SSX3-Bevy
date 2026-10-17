//! The radar (`.ssb` blocks of kind 21, one per race location): the line
//! the HUD's progress bar measures the riders' progress and their sides
//! along, and its checkpoints (`docs/formats/world.md` §2; read by the
//! game at `0x210618`, `docs/code/ui.md`, *The progress bar*).
//!
//! A header of five words: the node count, the nodes' offset (0x14), the
//! checkpoint count, the checkpoints' offset, the line's length (a float,
//! cm). A node is five floats: the unit normal in x and y (the direction to
//! the next node turned a quarter left), its point in x and y, and its
//! distance along the line. A checkpoint is its kind (0 the start, 1 a
//! checkpoint, 2 the finish) and its distance along the line.

use crate::bytes::Reader;
use crate::{Result, bad};

const FORMAT: &str = "radar";

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Radar {
    pub nodes: Vec<Node>,
    /// Kind and distance along the line (cm).
    pub checkpoints: Vec<(i32, f32)>,
    /// `+0x10`: the line's length (cm), the last node's distance.
    pub length: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Node {
    /// The unit normal to the line here, in x and y (to its left).
    pub normal: [f32; 2],
    /// The node's point, x and y (cm).
    pub point: [f32; 2],
    /// The distance along the line to it (cm).
    pub along: f32,
}

pub fn parse(data: &[u8]) -> Result<Radar> {
    let mut r = Reader::new(data, FORMAT);
    let nodes = r.u32_le()? as usize;
    let nodes_at = r.u32_le()? as usize;
    let checkpoints = r.u32_le()? as usize;
    let checkpoints_at = r.u32_le()? as usize;
    let length = r.f32_le()?;
    if nodes == 0 || nodes > data.len() / 20 || checkpoints > data.len() / 8 {
        return Err(bad(FORMAT, format!("{nodes} nodes and {checkpoints} checkpoints in {} bytes", data.len())));
    }
    r.seek(nodes_at)?;
    let mut ns = Vec::with_capacity(nodes);
    for _ in 0..nodes {
        let f = [r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?];
        ns.push(Node { normal: [f[0], f[1]], point: [f[2], f[3]], along: f[4] });
    }
    r.seek(checkpoints_at)?;
    let mut cs = Vec::with_capacity(checkpoints);
    for _ in 0..checkpoints {
        cs.push((r.u32_le()? as i32, r.f32_le()?));
    }
    Ok(Radar { nodes: ns, checkpoints: cs, length })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_radar() {
        let mut b = Vec::new();
        for w in [2u32, 0x14, 2, 0x3C] {
            b.extend_from_slice(&w.to_le_bytes());
        }
        b.extend_from_slice(&100.0f32.to_le_bytes());
        for f in [0.0f32, 1.0, 10.0, 20.0, 0.0, 0.0, 1.0, 110.0, 20.0, 100.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        for (k, d) in [(0u32, 0.0f32), (2, 100.0)] {
            b.extend_from_slice(&k.to_le_bytes());
            b.extend_from_slice(&d.to_le_bytes());
        }
        let r = parse(&b).unwrap();
        assert_eq!(r.length, 100.0);
        assert_eq!(r.nodes[1], Node { normal: [0.0, 1.0], point: [110.0, 20.0], along: 100.0 });
        assert_eq!(r.checkpoints, vec![(0, 0.0), (2, 100.0)]);
        assert!(parse(&b[..0x30]).is_err());
    }
}
