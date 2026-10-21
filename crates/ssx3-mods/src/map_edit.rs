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
//!
//! [[path]]               # a race-line piece's or an AI line's points, all of them
//! block = [8, 0]         # the paths' block: location, resource id
//! line = "race"          # or "ai"
//! index = 3
//! points = [[-131878.5, 13856.2, -228770.8], [-131000.0, 13900.0, -229200.0]]
//!
//! [[marker]]             # a start slot or a checkpoint
//! block = [8, 0]
//! kind = "start"         # or "checkpoint"
//! index = 0              # its place in the block's list
//! position = [-131878.5, 13856.2, -228770.8]
//! direction = [-0.986, -0.165, 0.0]   # optional
//! ```
//!
//! A path's new points make its steps again (each a direction, unit across
//! the ground with the rise per unit run, and the run's length, as the file
//! holds them), its box (the disc's margin round the points kept) and its
//! events' distances along it (each kept at its place on the segment it
//! was on, or at its share of the length when the points' count changed).
//! A race-line piece's distance to the finish changes by its change of
//! length, and so does each piece before it: a piece ending within 10 m of
//! its start whose distance is its own length plus the piece's (the file's
//! rule, `docs/formats/world.md` §7), and so on back to the first.

use glam::{Mat3, Vec3};
use ssx3_formats::world::World;
use ssx3_formats::world::aip;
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
    Path(PathEdit),
    Marker(MarkerEdit),
}

/// Which of a block's lists a path is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Line {
    /// The race line's pieces ([`aip::Paths::track`]).
    Race,
    /// The AI lines ([`aip::Paths::ai`]).
    Ai,
}

/// A path's points, all of them (cm, game space).
#[derive(Debug, Clone, PartialEq)]
pub struct PathEdit {
    /// The paths' block: location, resource id.
    pub block: (u8, u32),
    pub line: Line,
    pub index: u32,
    pub points: Vec<Vec3>,
}

/// Which of a block's marker lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MarkerKind {
    Start,
    Checkpoint,
}

/// A start slot or checkpoint moved, and turned when `direction` is given.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerEdit {
    pub block: (u8, u32),
    pub kind: MarkerKind,
    pub index: u32,
    pub position: Vec3,
    pub direction: Option<Vec3>,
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
    pub paths: usize,
    pub markers: usize,
    /// The path and marker edits that couldn't be made, and why.
    pub refused: Vec<String>,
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
                let edit = match key.as_str() {
                    "remove" => instance_id(t).map(Edit::Remove),
                    "move" => instance_id(t).and_then(|id| Ok(Edit::Move(id, place(t)?))),
                    "copy" => instance_id(t).and_then(|id| Ok(Edit::Copy(id, place(t)?))),
                    "path" => path_edit(t).map(Edit::Path),
                    "marker" => marker_edit(t).map(Edit::Marker),
                    _ => return Err(format!("unknown edit [[{key}]] (move, copy, remove, path, marker)")),
                };
                edits.push(edit.map_err(|e| format!("{key} {n}: {e}"))?);
            }
        }
        Ok(Edits { edits })
    }

    /// Applies the edits to `w`: the copies, the moves, the removals, then
    /// the paths and the markers.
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
        for e in &self.edits {
            let done = match e {
                Edit::Path(p) => paths_of(w, p.block).ok_or("no such block").and_then(|paths| set_points(paths, p.line, p.index, &p.points)).map(|()| report.paths += 1),
                Edit::Marker(m) => paths_of(w, m.block).ok_or("no such block").and_then(|paths| set_marker(paths, m)).map(|()| report.markers += 1),
                _ => Ok(()),
            };
            if let Err(why) = done {
                report.refused.push(format!("{e:?}: {why}"));
            }
        }
        report
    }
}

/// The paths' block `(location, resource id)`.
pub fn paths_of(w: &mut World, (location, id): (u8, u32)) -> Option<&mut aip::Paths> {
    w.paths.iter_mut().find(|(l, r, _)| *l == location && *r == id).map(|(_, _, p)| p)
}

/// A path's length along the ground: its steps' lengths.
fn ground_length(points: &[Vec3]) -> Vec<f32> {
    let mut along = vec![0.0];
    for w in points.windows(2) {
        along.push(along.last().unwrap() + (w[1] - w[0]).truncate().length());
    }
    along
}

/// Where `d` along the old path lies on the new one: on the same segment
/// at the same share of it, or (the count changed) at the same share of
/// the whole.
fn remap(d: f32, old: &[f32], new: &[f32]) -> f32 {
    let (old_len, new_len) = (*old.last().unwrap(), *new.last().unwrap());
    if old.len() != new.len() || old_len <= 0.0 {
        return if old_len > 0.0 { d / old_len * new_len } else { 0.0 };
    }
    let k = old.partition_point(|&a| a <= d).clamp(1, old.len() - 1);
    let (a, b) = (old[k - 1], old[k]);
    let share = if b > a { ((d - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
    new[k - 1] + share * (new[k] - new[k - 1])
}

/// Path `index` of `line` given new points (at least two, no two within
/// 1 cm across the ground): its steps, box and events made again, and the
/// race pieces' distances to the finish as the module's docs say.
pub fn set_points(paths: &mut aip::Paths, line: Line, index: u32, points: &[Vec3]) -> Result<(), &'static str> {
    if points.len() < 2 {
        return Err("a path needs two points");
    }
    if points.windows(2).any(|w| (w[1] - w[0]).truncate().length() < 1.0) {
        return Err("two points of the path are within 1 cm across the ground");
    }
    let list = match line {
        Line::Race => &paths.track,
        Line::Ai => &paths.ai,
    };
    let old = list.get(index as usize).ok_or("no such path")?.clone();
    if old.points.len() < 2 {
        return Err("the path had no line");
    }
    let old_points: Vec<Vec3> = old.points.iter().map(|&p| Vec3::from(p)).collect();
    let (old_along, new_along) = (ground_length(&old_points), ground_length(points));
    // The disc's margin round its points, kept round the new ones.
    let extent = |ps: &[Vec3]| ps.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    let (lo, hi) = extent(&old_points);
    let (margin_lo, margin_hi) = ((lo - Vec3::from(old.bounds[0])).max(Vec3::ZERO), (Vec3::from(old.bounds[1]) - hi).max(Vec3::ZERO));
    let (lo, hi) = extent(points);
    let mut p = old.clone();
    p.points = points.iter().map(|q| q.to_array()).collect();
    p.steps = points
        .windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let run = d.truncate().length();
            [d.x / run, d.y / run, d.z / run, run]
        })
        .collect();
    p.bounds = [(lo - margin_lo).to_array(), (hi + margin_hi).to_array()];
    for e in &mut p.events {
        (e.2, e.3) = (remap(e.2, &old_along, &new_along), remap(e.3, &old_along, &new_along));
    }
    match line {
        Line::Ai => paths.ai[index as usize] = p,
        Line::Race => {
            let change = new_along.last().unwrap() - old_along.last().unwrap();
            p.to_finish += change;
            let before: Vec<(Vec3, Vec3, f32, f32)> = paths
                .track
                .iter()
                .map(|q| {
                    let first = q.points.first().map_or(Vec3::ZERO, |&a| Vec3::from(a));
                    let last = q.points.last().map_or(Vec3::ZERO, |&a| Vec3::from(a));
                    (first, last, q.to_finish, q.steps.iter().map(|s| s[3]).sum())
                })
                .collect();
            paths.track[index as usize] = p;
            // Back along the pieces before it, each moved by the change.
            let mut moved = vec![false; before.len()];
            moved[index as usize] = true;
            let mut queue = vec![index as usize];
            while let Some(t) = queue.pop() {
                let (start, _, to_finish, _) = before[t];
                for (j, &(_, end, f, len)) in before.iter().enumerate() {
                    if !moved[j] && end.truncate().distance(start.truncate()) < 1000.0 && (f - (len + to_finish)).abs() <= (0.005 * f.abs()).max(100.0) {
                        moved[j] = true;
                        paths.track[j].to_finish += change;
                        queue.push(j);
                    }
                }
            }
        }
    }
    Ok(())
}

/// A start slot or checkpoint moved (and turned).
pub fn set_marker(paths: &mut aip::Paths, m: &MarkerEdit) -> Result<(), &'static str> {
    let list = match m.kind {
        MarkerKind::Start => &mut paths.starts,
        MarkerKind::Checkpoint => &mut paths.checkpoints,
    };
    let marker = list.get_mut(m.index as usize).ok_or("no such marker")?;
    marker.position = m.position.to_array();
    if let Some(d) = m.direction {
        marker.direction = d.normalize_or(Vec3::from(marker.direction)).to_array();
    }
    Ok(())
}

impl Edits {
    /// The file's text for these edits ([`Edits::parse`] reads it back).
    pub fn to_toml(&self) -> String {
        let mut out = String::from("# map-edit's file (docs/mods.md, map-edit): ids [location, index], offsets in cm on the game's axes (Z up), yaw in degrees.\n");
        let v = |p: Vec3| format!("[{:?}, {:?}, {:?}]", p.x, p.y, p.z);
        for e in &self.edits {
            let (kind, (l, n), p) = match e {
                Edit::Copy(id, p) => ("copy", *id, Some(p)),
                Edit::Move(id, p) => ("move", *id, Some(p)),
                Edit::Remove(id) => ("remove", *id, None),
                Edit::Path(p) => {
                    let line = match p.line {
                        Line::Race => "race",
                        Line::Ai => "ai",
                    };
                    let points: Vec<String> = p.points.iter().map(|&q| v(q)).collect();
                    out += &format!("\n[[path]]\nblock = [{}, {}]\nline = \"{line}\"\nindex = {}\npoints = [{}]\n", p.block.0, p.block.1, p.index, points.join(", "));
                    continue;
                }
                Edit::Marker(m) => {
                    let kind = match m.kind {
                        MarkerKind::Start => "start",
                        MarkerKind::Checkpoint => "checkpoint",
                    };
                    out += &format!("\n[[marker]]\nblock = [{}, {}]\nkind = \"{kind}\"\nindex = {}\nposition = {}\n", m.block.0, m.block.1, m.index, v(m.position));
                    if let Some(d) = m.direction {
                        out += &format!("direction = {}\n", v(d));
                    }
                    continue;
                }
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

fn block(t: &toml::Table) -> Result<(u8, u32), String> {
    let a = t.get("block").and_then(|v| v.as_array()).ok_or("expected block = [location, resource id]")?;
    match a.as_slice() {
        [l, n] => Ok((
            l.as_integer().and_then(|l| u8::try_from(l).ok()).ok_or("the location: 0 to 255")?,
            n.as_integer().and_then(|n| u32::try_from(n).ok()).ok_or("the resource id: a whole number from 0")?,
        )),
        _ => Err("expected block = [location, resource id]".into()),
    }
}

fn index(t: &toml::Table) -> Result<u32, String> {
    t.get("index").and_then(|v| v.as_integer()).and_then(|n| u32::try_from(n).ok()).ok_or_else(|| "expected index = a whole number from 0".into())
}

fn vec3(v: &toml::Value) -> Option<Vec3> {
    let a: Vec<f32> = v.as_array()?.iter().map(number).collect::<Option<_>>()?;
    let [x, y, z] = a[..] else { return None };
    Some(Vec3::new(x, y, z))
}

fn path_edit(t: &toml::Table) -> Result<PathEdit, String> {
    let line = match t.get("line").and_then(|v| v.as_str()) {
        Some("race") => Line::Race,
        Some("ai") => Line::Ai,
        _ => return Err("expected line = \"race\" or \"ai\"".into()),
    };
    let points: Vec<Vec3> = t.get("points").and_then(|v| v.as_array()).ok_or("expected points = [[x, y, z], ...]")?.iter().map(vec3).collect::<Option<_>>().ok_or("points: each [x, y, z]")?;
    Ok(PathEdit { block: block(t)?, line, index: index(t)?, points })
}

fn marker_edit(t: &toml::Table) -> Result<MarkerEdit, String> {
    let kind = match t.get("kind").and_then(|v| v.as_str()) {
        Some("start") => MarkerKind::Start,
        Some("checkpoint") => MarkerKind::Checkpoint,
        _ => return Err("expected kind = \"start\" or \"checkpoint\"".into()),
    };
    let position = t.get("position").and_then(vec3).ok_or("expected position = [x, y, z]")?;
    let direction = match t.get("direction") {
        Some(v) => Some(vec3(v).ok_or("direction = [x, y, z]")?),
        None => None,
    };
    Ok(MarkerEdit { block: block(t)?, kind, index: index(t)?, position, direction })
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

    fn path(points: &[[f32; 3]], to_finish: f32) -> aip::Path {
        let ps: Vec<Vec3> = points.iter().map(|&p| Vec3::from(p)).collect();
        let steps = ps.windows(2).map(|w| {
            let d = w[1] - w[0];
            let run = d.truncate().length();
            [d.x / run, d.y / run, d.z / run, run]
        });
        let (lo, hi) = ps.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)));
        aip::Path { kind: 1, to_finish, words: [0, 0], items: Vec::new(), bounds: [(lo - 50.0).to_array(), (hi + 50.0).to_array()], points: points.to_vec(), steps: steps.collect(), events: vec![(0, 0, 500.0, 1000.0)] }
    }

    #[test]
    fn a_race_piece_made_longer_moves_the_pieces_before_it() {
        // Three pieces in a row, 1000 cm each, and a fourth elsewhere.
        let mut paths = aip::Paths::default();
        paths.track.push(path(&[[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]], 3000.0));
        paths.track.push(path(&[[1000.0, 0.0, 0.0], [2000.0, 0.0, 0.0]], 2000.0));
        paths.track.push(path(&[[2000.0, 0.0, 0.0], [3000.0, 0.0, 0.0]], 1000.0));
        paths.track.push(path(&[[0.0, 90000.0, 0.0], [1000.0, 90000.0, 0.0]], 2000.0));
        // The middle one bent out: 2 × 1000 cm across the ground.
        set_points(&mut paths, Line::Race, 1, &[Vec3::new(1000.0, 0.0, 0.0), Vec3::new(1000.0, 1000.0, -300.0), Vec3::new(2000.0, 1000.0, -300.0)]).unwrap();
        let f: Vec<f32> = paths.track.iter().map(|p| p.to_finish).collect();
        assert_eq!(f, [4000.0, 3000.0, 1000.0, 2000.0]);
        let p = &paths.track[1];
        assert_eq!(p.steps, [[0.0, 1.0, -0.3, 1000.0], [1.0, 0.0, 0.0, 1000.0]]);
        assert_eq!(p.bounds, [[950.0, -50.0, -350.0], [2050.0, 1050.0, 50.0]]);
        // The event over the first segment's second half, the point count
        // changed: at its share of the whole.
        assert_eq!(p.events[0], (0, 0, 1000.0, 2000.0));
        assert!(set_points(&mut paths, Line::Race, 1, &[Vec3::ZERO]).is_err());
        assert!(set_points(&mut paths, Line::Ai, 0, &[Vec3::ZERO, Vec3::X * 100.0]).is_err());
    }

    #[test]
    fn an_event_keeps_its_place_on_its_segment() {
        let old = ground_length(&[Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(300.0, 0.0, 0.0)]);
        let new = ground_length(&[Vec3::ZERO, Vec3::new(200.0, 0.0, 0.0), Vec3::new(300.0, 0.0, 0.0)]);
        assert_eq!((remap(50.0, &old, &new), remap(200.0, &old, &new), remap(300.0, &old, &new)), (100.0, 250.0, 300.0));
    }

    #[test]
    fn path_and_marker_edits_read_back_and_apply() {
        let e = Edits { edits: vec![
            Edit::Path(PathEdit { block: (8, 0), line: Line::Ai, index: 0, points: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(500.5, 0.0, -20.0)] }),
            Edit::Marker(MarkerEdit { block: (8, 0), kind: MarkerKind::Start, index: 0, position: Vec3::new(1.0, 2.0, 3.0), direction: Some(Vec3::new(0.0, 2.0, 0.0)) }),
            Edit::Marker(MarkerEdit { block: (9, 0), kind: MarkerKind::Checkpoint, index: 0, position: Vec3::ZERO, direction: None }),
        ] };
        // Read back by kind (the file's tables come by name), each kind in its order.
        let back = Edits::parse(&e.to_toml()).unwrap();
        assert_eq!(back.edits, [e.edits[1].clone(), e.edits[2].clone(), e.edits[0].clone()]);
        let mut w = world();
        let mut paths = aip::Paths::default();
        paths.ai.push(path(&[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]], 0.0));
        paths.starts.push(aip::Marker { index: 0, position: [0.0; 3], direction: [1.0, 0.0, 0.0], order: 0, piece: 0 });
        w.paths.push((8, 0, paths));
        let r = e.apply(&mut w);
        assert_eq!((r.paths, r.markers, r.refused.len()), (1, 1, 1));
        let paths = &w.paths[0].2;
        assert_eq!(paths.ai[0].steps.len(), 1);
        assert_eq!((paths.starts[0].position, paths.starts[0].direction), ([1.0, 2.0, 3.0], [0.0, 1.0, 0.0]));
    }

    #[test]
    fn a_removal_and_a_missing_id() {
        let mut w = world();
        let r = Edits { edits: vec![Edit::Remove((8, 1)), Edit::Move((9, 0), Place::default())] }.apply(&mut w);
        assert_eq!((r.removed, r.missing.clone()), (1, vec![(9, 0)]));
        assert_eq!(w.instances.iter().map(|(_, i)| i.id).collect::<Vec<_>>(), [(8, 0)]);
    }
}
