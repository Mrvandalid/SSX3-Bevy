//! AI and race paths (`.ssb` blocks of kind 14). Spec: `docs/formats/world.md` §6.
//!
//! Each location has three blocks: resource id 0 (the location's paths), 1 and
//! 2 (named race and show-off paths in SSX-Library; small, often empty).
//! A path is a start point plus steps: each step is a unit direction and a
//! length, so point `n` is `start + Σ dirᵢ · lenᵢ` for `i ≤ n`.

use crate::bytes::Reader;
use crate::{Result, bad};

use super::patch::Vec3;

const FORMAT: &str = "AIP";

#[derive(Debug, Clone, Default)]
pub struct Paths {
    /// Lines AI riders follow (64 in a large location).
    pub ai: Vec<Path>,
    /// The race line in pieces. Pieces join end to start; a location can end in
    /// alternative pieces (branches), each reaching the finish.
    pub track: Vec<Path>,
    /// The 8-byte records of the first trailing table (six per block, mostly zero), raw.
    pub table8: Vec<[u8; 8]>,
    /// Start slots on the grid (the second trailing table's kind 0 records).
    pub starts: Vec<Marker>,
    /// Checkpoints along the race (kind 1); index 0 is at the finish.
    pub checkpoints: Vec<Marker>,
}

/// A record of the second trailing table (40 bytes).
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub index: u32,
    pub position: Vec3,
    /// A unit direction: the way a start slot faces, or the race's direction at a checkpoint.
    pub direction: Vec3,
    /// The AI path (index into [`Paths::ai`]) the marker sets out on: a start
    /// slot's rider starts on it (`pathman_read_starts` `0x26B5A8` keeps it
    /// at the record's `+0x24`, `rider_paths_start` `0x112180` reads it).
    pub order: u32,
    /// The race-line piece (index into [`Paths::track`]) the marker lies on.
    pub piece: u32,
}

#[derive(Debug, Clone)]
pub struct Path {
    /// For track paths, the first header word (1 for every race-line piece seen
    /// so far); for AI paths, 0.
    pub kind: u32,
    /// For track paths, the distance from this piece's start to the finish line
    /// (cm): it equals this piece's length plus the next piece's value. 0 for AI paths.
    pub to_finish: f32,
    /// For track paths, the two header words after `kind`, not yet understood.
    pub words: [u32; 2],
    /// For AI paths, the header items (`path_read`, `0x269EA8`): id and
    /// value; id 100 the flags word (`+0x38`, 46 when missing), id 101 open
    /// (`+0x3C`, 1 when missing).
    pub items: Vec<(u32, u32)>,
    /// The bounding box (min, max).
    pub bounds: [[f32; 3]; 2],
    /// Absolute points: the start, then one per step.
    pub points: Vec<Vec3>,
    /// The steps as the file holds them (and the game keeps them, the
    /// path's `+0x18`): a direction (unit in x and y, z the slope) and a
    /// length along the ground.
    pub steps: Vec<[f32; 4]>,
    /// `(type, value, start, end)`; start and end are distances along the path (cm).
    pub events: Vec<(u32, u32, f32, f32)>,
}

pub fn parse(data: &[u8]) -> Result<Paths> {
    let mut out = Paths::default();
    if data.is_empty() {
        return Ok(out);
    }
    let mut r = Reader::new(data, FORMAT);
    r.u32_le()?; // 0x69696969
    let ai = r.u32_le()?;
    for _ in 0..ai {
        let count = r.u32_le()?;
        let mut items = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let (id, size) = (r.u32_le()?, r.u32_le()? as usize);
            if size == 4 {
                items.push((id, r.u32_le()?));
            } else {
                r.bytes(size)?;
            }
        }
        out.ai.push(Path { items, ..path_body(&mut r, 0, 0.0)? });
    }
    let track = r.u32_le()?;
    for _ in 0..track {
        let kind = r.u32_le()?;
        let words = [r.u32_le()?, r.u32_le()?];
        let to_finish = r.f32_le()?;
        out.track.push(Path { words, ..path_body(&mut r, kind, to_finish)? });
    }
    // Two tables not yet understood: 8-byte and 40-byte records.
    let n = r.u32_le()? as usize;
    for _ in 0..n {
        out.table8.push(r.array()?);
    }
    let n = r.u32_le()? as usize;
    for _ in 0..n {
        let (index, kind) = (r.u32_le()?, r.u32_le()?);
        let position = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        let direction = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        let m = Marker { index, position, direction, order: r.u32_le()?, piece: r.u32_le()? };
        match kind {
            0 => out.starts.push(m),
            1 => out.checkpoints.push(m),
            k => return Err(bad(FORMAT, format!("marker kind {k}"))),
        }
    }
    if r.pos() != data.len() {
        return Err(bad(FORMAT, format!("{} bytes left after the last table", data.len() - r.pos())));
    }
    Ok(out)
}

/// Point and event counts, start, bounding box, steps, events.
fn path_body(r: &mut Reader, kind: u32, to_finish: f32) -> Result<Path> {
    let steps = r.u32_le()? as usize;
    let events = r.u32_le()? as usize;
    if steps > r.len() / 16 || events > r.len() / 16 {
        return Err(bad(FORMAT, format!("{steps} steps and {events} events cannot fit")));
    }
    let start = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
    let bounds = [[r.f32_le()?, r.f32_le()?, r.f32_le()?], [r.f32_le()?, r.f32_le()?, r.f32_le()?]];
    let mut points = Vec::with_capacity(steps + 1);
    points.push(start);
    let mut p = start;
    let mut kept = Vec::with_capacity(steps);
    for _ in 0..steps {
        let (x, y, z, len) = (r.f32_le()?, r.f32_le()?, r.f32_le()?, r.f32_le()?);
        p = [p[0] + x * len, p[1] + y * len, p[2] + z * len];
        points.push(p);
        kept.push([x, y, z, len]);
    }
    let events = (0..events).map(|_| Ok((r.u32_le()?, r.u32_le()?, r.f32_le()?, r.f32_le()?))).collect::<Result<_>>()?;
    Ok(Path { kind, to_finish, words: [0; 2], items: Vec::new(), bounds, points, steps: kept, events })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build() -> Vec<u8> {
        let mut d = Vec::new();
        let mut put = |v: &[u32]| v.iter().for_each(|x| d.extend_from_slice(&x.to_le_bytes()));
        put(&[0x6969_6969, 1]);
        put(&[2, 100, 4, 44, 101, 4, 0]); // header items: flags 44, closed
        put(&[2, 1]); // two steps, one event
        let f = |x: f32| x.to_bits();
        put(&[f(10.0), f(0.0), f(5.0)]); // start
        put(&[0; 6]); // bbox
        put(&[f(1.0), f(0.0), f(0.0), f(3.0)]); // +3 x
        put(&[f(0.0), f(0.0), f(-1.0), f(2.0)]); // -2 z
        put(&[300, 0, f(1.0), f(1.0)]);
        put(&[1]); // one track path
        put(&[1, 0, 4, f(4.0), 1, 0]);
        put(&[0, 0, 0, 0, 0, 0, 0, 0, 0]);
        put(&[f(0.0), f(1.0), f(0.0), f(4.0)]);
        put(&[1, 7, 8, 1]); // one 8-byte record, one marker:
        put(&[0, 0, f(1.0), f(2.0), f(3.0), f(0.0), f(1.0), f(0.0), 2, 0]); // start slot 0
        d
    }

    #[test]
    fn accumulates_steps() {
        let p = parse(&build()).unwrap();
        assert_eq!(p.ai[0].items, [(100, 44), (101, 0)]);
        assert_eq!(p.ai[0].points, [[10.0, 0.0, 5.0], [13.0, 0.0, 5.0], [13.0, 0.0, 3.0]]);
        assert_eq!(p.ai[0].events, [(300, 0, 1.0, 1.0)]);
        assert_eq!((p.track[0].kind, p.track[0].to_finish), (1, 4.0));
        assert_eq!(p.track[0].points[1], [0.0, 4.0, 0.0]);
        assert_eq!(p.starts, [Marker { index: 0, position: [1.0, 2.0, 3.0], direction: [0.0, 1.0, 0.0], order: 2, piece: 0 }]);
        assert!(parse(&build()[..40]).is_err());
    }

    /// Every path block in the world parses to its exact length.
    #[test]
    fn retail_paths_parse() {
        let Some(path) = crate::test_data::iso_path() else { return };
        let mut iso = crate::iso::Iso::open(std::io::BufReader::new(std::fs::File::open(path).unwrap())).unwrap();
        let e = iso.find("DATA/WORLDS/BAM.BIG").unwrap().unwrap();
        let first = iso.read_range(&e, 0, 16).unwrap();
        let header = iso.read_range(&e, 0, crate::big::header_len(&first).unwrap()).unwrap();
        let m = crate::big::parse_index(&header).unwrap().members.into_iter().find(|m| m.name.ends_with(".ssb")).unwrap();
        let ssb = iso.read_range(&e, m.offset.into(), m.size as usize).unwrap();
        let (mut blocks, mut track) = (0, 0);
        for g in super::super::ssb::groups(&ssb).unwrap() {
            for b in super::super::ssb::blocks(&g).unwrap().into_iter().filter(|b| b.kind == 14) {
                let p = parse(b.data).unwrap_or_else(|err| panic!("location {} id {}: {err}", b.track, b.rid));
                blocks += 1;
                track += p.track.len();
            }
        }
        assert_eq!(blocks, 147);
        assert!(track > 0);
    }
}
