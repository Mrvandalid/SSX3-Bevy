//! The `map-edit` mod (`docs/mods.md`, *map-edit*; `docs/map-mods.md`): the
//! world's placed models (its instances) moved, copied or taken out as the
//! world loads, from a file of edits. The game's world is one parse
//! (`ssx3_formats::world::World`) that everything after it reads (the
//! drawing, the collision, the octree, the streaming's boxes, the scripts),
//! so the edits act on it once, before any of those are built, and the
//! rest follows them.
//!
//! An instance keeps its place four times over: its stored rows (a rotation
//! and the place), its matrix (the rows with its scale), its box and its
//! sphere. An edit changes all four together. A copy is placed from its
//! original as on the disc (the copies are made before the moves), takes a
//! new id at the end of its location's (in the file's order), with the
//! original's script entry (how it collides) and flags but no event scripts,
//! and streams with the original (its page bytes), so it is drawn when the
//! original's page is in. The moves and removals name the disc's instances.
//!
//! The file (TOML; ids as `ssx3-extract world-near` lists them,
//! `[location, index]`; offsets in centimetres on the
//! game's axes, Z up):
//!
//! ```toml
//! [[remove]]
//! instance = [8, 206]
//!
//! [[move]]
//! instance = [8, 716]
//! offset = [0, 0, 500]   # 5 m up
//! yaw = 90               # degrees about its own place, counter-clockwise from above
//! scale = 1.5
//!
//! [[copy]]
//! instance = [8, 716]
//! offset = [1000, 0, 0]
//! ```

use glam::{Mat3, Vec3};
use ssx3_formats::world::World;
use ssx3_formats::world::model::{Instance, ObjectId};

use crate::{ModOption, OptionKind};

/// The mod's options: the file of edits.
pub const OPTIONS: [ModOption; 1] = [ModOption {
    key: "file",
    label: "Edits file",
    about: "The TOML file of edits ([[move]], [[copy]], [[remove]]): relative to the working directory, else beside extracted/. Set it in the settings file.",
    unit: "",
    kind: OptionKind::Text { default: "map-edits.toml" },
    default: 0.0,
}];

/// Where an instance goes, relative to where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// Added to its place (cm, game axes).
    pub offset: Vec3,
    /// Turned about its own place and the up axis (degrees, counter-clockwise
    /// seen from above).
    pub yaw: f32,
    /// Its scale multiplied by this.
    pub scale: f32,
}

impl Default for Place {
    fn default() -> Self {
        Place { offset: Vec3::ZERO, yaw: 0.0, scale: 1.0 }
    }
}

/// One edit.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    Remove(ObjectId),
    Move(ObjectId, Place),
    Copy(ObjectId, Place),
}

/// A file's edits, in its order within each kind: the copies (each of the
/// instance as on the disc), then the moves, then the removals.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Edits {
    pub edits: Vec<Edit>,
}

/// What [`Edits::apply`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub moved: usize,
    pub copied: usize,
    pub removed: usize,
    /// The edits naming an instance the world doesn't have.
    pub missing: Vec<ObjectId>,
    /// Each copy's id, in the file's order (`None`: its original missing).
    pub copies: Vec<Option<ObjectId>>,
}

impl Edits {
    /// Reads a file's text.
    pub fn parse(text: &str) -> Result<Edits, String> {
        let table: toml::Table = text.parse().map_err(|e| format!("{e}"))?;
        let mut edits = Vec::new();
        for (key, value) in &table {
            let list = value.as_array().ok_or_else(|| format!("{key}: expected [[{key}]] tables"))?;
            for (n, item) in list.iter().enumerate() {
                let t = item.as_table().ok_or_else(|| format!("{key} {n}: expected a table"))?;
                let id = instance_id(t).map_err(|e| format!("{key} {n}: {e}"))?;
                edits.push(match key.as_str() {
                    "remove" => Edit::Remove(id),
                    "move" => Edit::Move(id, place(t).map_err(|e| format!("{key} {n}: {e}"))?),
                    "copy" => Edit::Copy(id, place(t).map_err(|e| format!("{key} {n}: {e}"))?),
                    _ => return Err(format!("unknown edit [[{key}]] (move, copy, remove)")),
                });
            }
        }
        Ok(Edits { edits })
    }

    /// Applies the edits to `w`: the copies, the moves, then the removals.
    pub fn apply(&self, w: &mut World) -> Report {
        let mut report = Report::default();
        let find = |w: &World, id: ObjectId| w.instances.iter().position(|(_, i)| i.id == id);
        for e in &self.edits {
            if let Edit::Copy(id, p) = e {
                let Some(k) = find(w, *id) else {
                    report.missing.push(*id);
                    report.copies.push(None);
                    continue;
                };
                let (location, mut copy) = w.instances[k].clone();
                let next = next_index(w, location);
                copy.id = (location, next);
                place_instance(&mut copy, p);
                // The original's script entry and flags (how it collides),
                // no event scripts of its own.
                if let Some((_, s)) = w.scripts.iter_mut().find(|(l, _)| *l == location) {
                    let (i, n) = (id.1 as usize, next as usize);
                    let entry = s.instance_entry.get(i).copied();
                    let flags = s.instance_flags.get(i).copied();
                    if let (Some(entry), Some(flags)) = (entry, flags) {
                        s.instance_entry.resize(n, u16::MAX);
                        s.instance_flags.resize(n, 0);
                        s.instance_entry.push(entry);
                        s.instance_flags.push(flags);
                    }
                    s.instance_events.resize(n + 1, None);
                }
                w.instances.push((location, copy));
                report.copies.push(Some((location, next)));
                report.copied += 1;
            }
        }
        for e in &self.edits {
            if let Edit::Move(id, p) = e {
                match find(w, *id) {
                    Some(k) => {
                        place_instance(&mut w.instances[k].1, p);
                        report.moved += 1;
                    }
                    None => report.missing.push(*id),
                }
            }
        }
        for e in &self.edits {
            if let Edit::Remove(id) = e {
                match find(w, *id) {
                    Some(k) => {
                        w.instances.remove(k);
                        report.removed += 1;
                    }
                    None => report.missing.push(*id),
                }
            }
        }
        report
    }
}

impl Edits {
    /// The file's text for these edits ([`Edits::parse`] reads it back).
    pub fn to_toml(&self) -> String {
        let mut out = String::from("# map-edit's file (docs/mods.md, map-edit): ids [location, index], offsets in cm on the game's axes (Z up), yaw in degrees.\n");
        for e in &self.edits {
            let (kind, (l, n), p) = match e {
                Edit::Copy(id, p) => ("copy", *id, Some(p)),
                Edit::Move(id, p) => ("move", *id, Some(p)),
                Edit::Remove(id) => ("remove", *id, None),
            };
            out += &format!("\n[[{kind}]]\ninstance = [{l}, {n}]\n");
            if let Some(p) = p {
                if p.offset != Vec3::ZERO {
                    out += &format!("offset = [{:?}, {:?}, {:?}]\n", p.offset.x, p.offset.y, p.offset.z);
                }
                if p.yaw != 0.0 {
                    out += &format!("yaw = {:?}\n", p.yaw);
                }
                if p.scale != 1.0 {
                    out += &format!("scale = {:?}\n", p.scale);
                }
            }
        }
        out
    }
}

/// The first index past every instance's and script table's of `location`.
fn next_index(w: &World, location: u8) -> u32 {
    let instances = w.instances.iter().filter(|(l, _)| *l == location).map(|(_, i)| i.id.1 + 1).max().unwrap_or(0);
    let scripts = w.scripts.iter().filter(|(l, _)| *l == location).map(|(_, s)| s.instance_entry.len().max(s.instance_flags.len()).max(s.instance_events.len()) as u32).max().unwrap_or(0);
    instances.max(scripts)
}

/// Moves `i` by `p`, its rows, matrix, box and sphere together.
pub fn place_instance(i: &mut Instance, p: &Place) {
    let origin = Vec3::new(i.rows[3][0], i.rows[3][1], i.rows[3][2]);
    // Row vectors (a point times the matrix): turning by `turn` after the
    // instance's own rotation is its rotation times `turn`.
    let (s, c) = p.yaw.to_radians().sin_cos();
    let turn = Mat3::from_cols(Vec3::new(c, -s, 0.0), Vec3::new(s, c, 0.0), Vec3::Z);
    let to_world = |v: Vec3| turn.transpose() * v;
    let place = |q: Vec3| origin + p.offset + to_world(q - origin) * p.scale;
    for r in 0..3 {
        let row = to_world(Vec3::new(i.rows[r][0], i.rows[r][1], i.rows[r][2]));
        i.rows[r][..3].copy_from_slice(&row.to_array());
    }
    let moved = origin + p.offset;
    i.rows[3][..3].copy_from_slice(&moved.to_array());
    i.scale *= p.scale;
    i.matrix = i.rows;
    for row in &mut i.matrix[..3] {
        for x in &mut row[..3] {
            *x *= i.scale;
        }
    }
    let (lo, hi) = (Vec3::from(i.bounds.0), Vec3::from(i.bounds.1));
    let (mut new_lo, mut new_hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for k in 0..8 {
        let corner = Vec3::new(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z });
        let q = place(corner);
        new_lo = new_lo.min(q);
        new_hi = new_hi.max(q);
    }
    i.bounds = (new_lo.to_array(), new_hi.to_array());
    let centre = place(Vec3::new(i.sphere[0], i.sphere[1], i.sphere[2]));
    i.sphere = [centre.x, centre.y, centre.z, i.sphere[3] * p.scale];
}

fn instance_id(t: &toml::Table) -> Result<ObjectId, String> {
    let a = t.get("instance").and_then(|v| v.as_array()).ok_or("expected instance = [location, index]")?;
    match a.as_slice() {
        [l, n] => {
            let l = l.as_integer().and_then(|l| u8::try_from(l).ok()).ok_or("the location: 0 to 255")?;
            let n = n.as_integer().and_then(|n| u32::try_from(n).ok()).ok_or("the index: a whole number from 0")?;
            Ok((l, n))
        }
        _ => Err("expected instance = [location, index]".into()),
    }
}

fn number(v: &toml::Value) -> Option<f32> {
    v.as_float().map(|f| f as f32).or_else(|| v.as_integer().map(|i| i as f32))
}

fn place(t: &toml::Table) -> Result<Place, String> {
    let mut p = Place::default();
    if let Some(v) = t.get("offset") {
        let a: Vec<f32> = v.as_array().ok_or("offset = [x, y, z]")?.iter().map(number).collect::<Option<_>>().ok_or("offset: numbers")?;
        let [x, y, z] = a[..] else { return Err("offset = [x, y, z]".into()) };
        p.offset = Vec3::new(x, y, z);
    }
    if let Some(v) = t.get("yaw") {
        p.yaw = number(v).ok_or("yaw: a number of degrees")?;
    }
    if let Some(v) = t.get("scale") {
        p.scale = number(v).filter(|s| *s > 0.0).ok_or("scale: a number above 0")?;
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::script::Scripts;

    fn instance(id: ObjectId, at: Vec3, scale: f32) -> Instance {
        let mut rows = [[0.0; 4]; 4];
        rows[0][0] = 1.0;
        rows[1][1] = 1.0;
        rows[2][2] = 1.0;
        rows[3] = [at.x, at.y, at.z, 1.0];
        let mut matrix = rows;
        for (r, row) in matrix.iter_mut().enumerate().take(3) {
            row[r] = scale;
        }
        // A model 2 × 4 × 1 m across at its origin, scaled.
        let half = Vec3::new(100.0, 200.0, 50.0) * scale;
        Instance { id, matrix, scale, rows, model: (id.0, 0), flags: 0xFFFF, bounds: ((at - half).to_array(), (at + half).to_array()), sphere: [at.x, at.y, at.z, 250.0 * scale], colours: Vec::new(), stream: (1, 7) }
    }

    fn world() -> World {
        let mut w = World::default();
        w.instances.push((8, instance((8, 0), Vec3::new(1000.0, 2000.0, 300.0), 1.0)));
        w.instances.push((8, instance((8, 1), Vec3::ZERO, 2.0)));
        let s = Scripts { instance_entry: vec![3, 4], instance_flags: vec![0x20, 0], instance_events: vec![Some(9), None], ..Default::default() };
        w.scripts.push((8, s));
        w
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    #[test]
    fn a_file_reads() {
        let e = Edits::parse("[[remove]]\ninstance = [8, 206]\n[[move]]\ninstance = [8, 716]\noffset = [0, 0, 500]\nyaw = 90\nscale = 1.5\n[[copy]]\ninstance = [8, 1]\n").unwrap();
        assert!(e.edits.contains(&Edit::Remove((8, 206))));
        assert!(e.edits.contains(&Edit::Move((8, 716), Place { offset: Vec3::new(0.0, 0.0, 500.0), yaw: 90.0, scale: 1.5 })));
        assert!(e.edits.contains(&Edit::Copy((8, 1), Place::default())));
        assert!(Edits::parse("[[paint]]\ninstance = [1, 2]\n").is_err());
        assert!(Edits::parse("[[move]]\ninstance = [300, 2]\n").is_err());
        assert!(Edits::parse("[[move]]\ninstance = [3, 2]\nscale = 0\n").is_err());
    }

    #[test]
    fn a_file_written_reads_back() {
        let e = Edits { edits: vec![Edit::Copy((8, 1), Place { offset: Vec3::new(1.5, -2.0, 300.0), yaw: 22.5, scale: 1.25 }), Edit::Move((8, 0), Place::default()), Edit::Remove((9, 4))] };
        assert_eq!(Edits::parse(&e.to_toml()).unwrap(), e);
    }

    #[test]
    fn a_copy_is_of_the_disc_place_and_moves_leave_it() {
        let mut w = world();
        let up = Place { offset: Vec3::new(0.0, 0.0, 100.0), ..Place::default() };
        let r = Edits { edits: vec![Edit::Move((8, 0), up), Edit::Copy((8, 0), Place::default()), Edit::Copy((7, 0), Place::default())] }.apply(&mut w);
        assert_eq!(r.copies, [Some((8, 2)), None]);
        assert!(close(w.instances[0].1.rows[3][..3].try_into().unwrap(), [1000.0, 2000.0, 400.0]));
        assert!(close(w.instances[2].1.rows[3][..3].try_into().unwrap(), [1000.0, 2000.0, 300.0]));
    }

    #[test]
    fn a_move_keeps_the_four_places_together() {
        let mut w = world();
        let r = Edits { edits: vec![Edit::Move((8, 0), Place { offset: Vec3::new(0.0, 0.0, 500.0), yaw: 90.0, scale: 2.0 })] }.apply(&mut w);
        assert_eq!((r.moved, r.missing.len()), (1, 0));
        let i = &w.instances[0].1;
        // Turned a quarter: the model's x axis now along the world's y.
        assert!(close(i.rows[0][..3].try_into().unwrap(), [0.0, 1.0, 0.0]));
        assert!(close(i.rows[1][..3].try_into().unwrap(), [-1.0, 0.0, 0.0]));
        assert!(close(i.matrix[0][..3].try_into().unwrap(), [0.0, 2.0, 0.0]));
        assert!(close(i.rows[3][..3].try_into().unwrap(), [1000.0, 2000.0, 800.0]));
        assert_eq!(i.scale, 2.0);
        // The box turned and doubled: 8 × 4 × 2 m about the new place.
        assert!(close(i.bounds.0, [600.0, 1800.0, 700.0]));
        assert!(close(i.bounds.1, [1400.0, 2200.0, 900.0]));
        assert!(close(i.sphere[..3].try_into().unwrap(), [1000.0, 2000.0, 800.0]));
        assert_eq!(i.sphere[3], 500.0);
    }

    #[test]
    fn a_copy_takes_a_new_id_and_the_originals_entry() {
        let mut w = world();
        let r = Edits { edits: vec![Edit::Copy((8, 0), Place { offset: Vec3::new(1000.0, 0.0, 0.0), ..Place::default() })] }.apply(&mut w);
        assert_eq!(r.copied, 1);
        let (l, c) = w.instances.last().unwrap();
        assert_eq!((*l, c.id, c.stream), (8, (8, 2), (1, 7)));
        assert!(close(c.rows[3][..3].try_into().unwrap(), [2000.0, 2000.0, 300.0]));
        let s = &w.scripts[0].1;
        assert_eq!((s.instance_entry[2], s.instance_flags[2], s.instance_events[2]), (3, 0x20, None));
        // The original untouched.
        assert!(close(w.instances[0].1.rows[3][..3].try_into().unwrap(), [1000.0, 2000.0, 300.0]));
    }

    #[test]
    fn a_removal_and_a_missing_id() {
        let mut w = world();
        let r = Edits { edits: vec![Edit::Remove((8, 1)), Edit::Move((9, 0), Place::default())] }.apply(&mut w);
        assert_eq!((r.removed, r.missing.clone()), (1, vec![(9, 0)]));
        assert_eq!(w.instances.iter().map(|(_, i)| i.id).collect::<Vec<_>>(), [(8, 0)]);
    }
}
