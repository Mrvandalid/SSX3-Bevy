//! Collision geometry for riding: the terrain and the models' collision hulls
//! as one triangle soup, binned on a horizontal grid. Game space throughout:
//! centimetres, Z up.
//!
//! Every triangle is two-sided: hits and contacts report the normal facing the
//! query, since about 9% of the patches face down by their own orientation.

use glam::{Mat4, Vec2, Vec3, Vec4};
use ssx3_formats::world::{World, model::ObjectId, names, patch::Patch};

use crate::rail::Rails;

/// Interpolate the vertex normals across the triangle (terrain); otherwise use the face normal.
pub const SMOOTH: u8 = 1;
/// From a model's collision hull (`.ssb` kind 12) rather than the terrain.
pub const HULL: u8 = 2;
/// A trigger volume the rider passes through (streaming, race state, backcountry).
pub const TRIGGER: u8 = 4;
/// A reset plane: touching it puts the rider back on the course.
pub const RESET: u8 = 8;
/// Triangles the board collides with: everything but triggers and reset planes.
const NOT_SOLID: u8 = TRIGGER | RESET;

/// What a collision hull is for, from its name (`docs/formats/world.md` §9).
/// The data holds no flag for it that we've found; the names are consistent:
/// `Reset_Plane`, `resetplane`, `Load`/`Unload`, `RaceRideState`, `startmode`,
/// `endmode`, `bcvolume`.
pub fn hull_role(name: &str) -> u8 {
    let n = name.to_ascii_lowercase();
    let base = n.split("_collidemodel").next().unwrap_or(&n);
    if base.contains("reset_plane") || base.contains("resetplane") {
        RESET
    } else if ["_load_", "_unload_", "ridestate", "startmode", "endmode", "volume"].iter().any(|k| base.contains(k)) {
        TRIGGER
    } else {
        0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Tri {
    pub v: [u32; 3],
    /// For terrain, the patch's surface type (the low half of header word 2,
    /// `docs/formats/world.md` §4); 0 for hulls.
    pub surface: u16,
    pub flags: u8,
    pub location: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    /// Distance along the ray.
    pub t: f32,
    pub point: Vec3,
    /// Unit normal facing the ray's origin; interpolated on terrain.
    pub normal: Vec3,
    /// Unit face normal facing the ray's origin.
    pub face_normal: Vec3,
    /// Unit face normal on the triangle's outward side (terrain: du × dv,
    /// up on the snow; hulls: outward), whichever side the ray came from.
    pub outward: Vec3,
    pub tri: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Contact {
    /// The closest point of the triangle to the sphere's centre.
    pub point: Vec3,
    /// Unit vector from `point` towards the centre.
    pub normal: Vec3,
    pub depth: f32,
    pub tri: u32,
}

/// Collects triangles, then bins them with [`Builder::build`].
#[derive(Default)]
pub struct Builder {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    tris: Vec<Tri>,
    sources: Vec<(u32, ObjectId)>,
}

impl Builder {
    /// Adds a mesh. `normals`, if given, are per vertex and mark the triangles
    /// [`SMOOTH`]. Degenerate triangles are dropped.
    pub fn add_mesh(&mut self, positions: &[Vec3], normals: Option<&[Vec3]>, triangles: impl IntoIterator<Item = [u32; 3]>, surface: u16, location: u8, flags: u8) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(positions);
        match normals {
            Some(n) => self.normals.extend(n.iter().map(|n| n.normalize_or_zero())),
            None => self.normals.extend(std::iter::repeat_n(Vec3::ZERO, positions.len())),
        }
        let flags = flags | if normals.is_some() { SMOOTH } else { 0 };
        for t in triangles {
            let [a, b, c] = t.map(|k| positions[k as usize]);
            if (b - a).cross(c - a).length_squared() > 1e-6 {
                self.tris.push(Tri { v: t.map(|k| base + k), surface, flags, location });
            }
        }
    }

    /// Marks the triangles added from now on as coming from collision block `id`.
    pub fn source(&mut self, id: ObjectId) {
        self.sources.push((self.tris.len() as u32, id));
    }

    /// Bins the triangles on a grid of `cell`-sized squares (cm) in the XY plane.
    pub fn build(self, cell: f32) -> CollisionWorld {
        let Builder { positions, normals, tris, sources } = self;
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for p in &positions {
            lo = lo.min(p.truncate());
            hi = hi.max(p.truncate());
        }
        if tris.is_empty() {
            (lo, hi) = (Vec2::ZERO, Vec2::ZERO);
        }
        let nx = (((hi.x - lo.x) / cell).floor() as i32 + 1).max(1);
        let ny = (((hi.y - lo.y) / cell).floor() as i32 + 1).max(1);
        let mut grid = Grid { origin: lo, cell, nx, ny, start: vec![0; (nx * ny) as usize + 1], items: Vec::new() };
        let spans: Vec<_> = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.v.map(|k| positions[k as usize].truncate());
                grid.cells(a.min(b).min(c), a.max(b).max(c))
            })
            .collect();
        // Count, then fill (compressed rows).
        let mut counts = vec![0u32; (nx * ny) as usize];
        for &(x0, y0, x1, y1) in &spans {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    counts[(y * nx + x) as usize] += 1;
                }
            }
        }
        let mut total = 0u32;
        for (i, c) in counts.iter().enumerate() {
            grid.start[i] = total;
            total += c;
        }
        grid.start[(nx * ny) as usize] = total;
        grid.items = vec![0; total as usize];
        let mut fill = grid.start.clone();
        for (i, &(x0, y0, x1, y1)) in spans.iter().enumerate() {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let c = (y * nx + x) as usize;
                    grid.items[fill[c] as usize] = i as u32;
                    fill[c] += 1;
                }
            }
        }
        CollisionWorld { positions, normals, tris, sources, grid, rails: Rails::default(), stalls: Rails::default() }
    }
}

struct Grid {
    origin: Vec2,
    cell: f32,
    nx: i32,
    ny: i32,
    /// `items[start[c]..start[c + 1]]` are the triangles touching cell `c`.
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    /// The cell range `(x0, y0, x1, y1)` covering a box, clamped to the grid.
    fn cells(&self, lo: Vec2, hi: Vec2) -> (i32, i32, i32, i32) {
        let ix = |x: f32| (((x - self.origin.x) / self.cell).floor() as i32).clamp(0, self.nx - 1);
        let iy = |y: f32| (((y - self.origin.y) / self.cell).floor() as i32).clamp(0, self.ny - 1);
        (ix(lo.x), iy(lo.y), ix(hi.x), iy(hi.y))
    }

    fn for_each(&self, lo: Vec2, hi: Vec2, mut f: impl FnMut(u32)) {
        let (x0, y0, x1, y1) = self.cells(lo, hi);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = (y * self.nx + x) as usize;
                for &t in &self.items[self.start[c] as usize..self.start[c + 1] as usize] {
                    f(t);
                }
            }
        }
    }
}

pub struct CollisionWorld {
    pub positions: Vec<Vec3>,
    /// Per vertex; zero where the triangles are not [`SMOOTH`].
    pub normals: Vec<Vec3>,
    pub tris: Vec<Tri>,
    /// `(first triangle, collision block id)`, in triangle order, for hull triangles.
    sources: Vec<(u32, ObjectId)>,
    grid: Grid,
    /// The rails to grind (none unless set, as [`from_world`] does).
    pub rails: Rails,
    /// The stall spots (`crate::stall`), likewise.
    pub stalls: Rails,
}

impl CollisionWorld {
    /// The collision block a hull triangle came from; `None` for terrain.
    pub fn source(&self, tri: u32) -> Option<ObjectId> {
        if self.tris.get(tri as usize)?.flags & HULL == 0 {
            return None;
        }
        let i = self.sources.partition_point(|&(first, _)| first <= tri);
        Some(self.sources.get(i.checked_sub(1)?)?.1)
    }

    pub fn corners(&self, tri: u32) -> [Vec3; 3] {
        self.tris[tri as usize].v.map(|k| self.positions[k as usize])
    }

    /// The closest hit of the ray `origin + t·dir`, `0 ≤ t ≤ max_t`; `dir` must be unit length.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_t: f32) -> Option<Hit> {
        let end = origin + dir * max_t;
        let mut best: Option<(f32, u32, f32, f32)> = None;
        self.grid.for_each(origin.truncate().min(end.truncate()), origin.truncate().max(end.truncate()), |i| {
            if self.tris[i as usize].flags & NOT_SOLID != 0 {
                return;
            }
            let [a, b, c] = self.corners(i);
            if let Some((t, u, v)) = ray_triangle(origin, dir, a, b, c)
                && t <= max_t
                && best.is_none_or(|(bt, ..)| t < bt)
            {
                best = Some((t, i, u, v));
            }
        });
        let (t, i, u, v) = best?;
        Some(self.hit(origin, dir, t, i, u, v))
    }

    /// Every hit of the ray `origin + t·dir`, `0 ≤ t ≤ max_t`, nearest first.
    pub fn raycast_all(&self, origin: Vec3, dir: Vec3, max_t: f32, out: &mut Vec<Hit>) {
        out.clear();
        let end = origin + dir * max_t;
        let mut found = Vec::new();
        self.grid.for_each(origin.truncate().min(end.truncate()), origin.truncate().max(end.truncate()), |i| {
            if self.tris[i as usize].flags & NOT_SOLID != 0 {
                return;
            }
            let [a, b, c] = self.corners(i);
            if let Some((t, u, v)) = ray_triangle(origin, dir, a, b, c)
                && t <= max_t
            {
                found.push((t, i, u, v));
            }
        });
        found.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.dedup_by_key(|h| h.1);
        out.extend(found.into_iter().map(|(t, i, u, v)| self.hit(origin, dir, t, i, u, v)));
    }

    fn hit(&self, origin: Vec3, dir: Vec3, t: f32, i: u32, u: f32, v: f32) -> Hit {
        let [a, b, c] = self.corners(i);
        let face = (b - a).cross(c - a).normalize();
        let sign = if face.dot(dir) > 0.0 { -1.0 } else { 1.0 };
        let face_normal = face * sign;
        let tri = &self.tris[i as usize];
        let normal = if tri.flags & SMOOTH != 0 {
            let [na, nb, nc] = tri.v.map(|k| self.normals[k as usize]);
            let n = (na * (1.0 - u - v) + nb * u + nc * v).normalize_or_zero() * sign;
            if n.dot(face_normal) > 0.2 { n } else { face_normal }
        } else {
            face_normal
        };
        Hit { t, point: origin + dir * t, normal, face_normal, outward: face, tri: i }
    }

    /// Every solid triangle within `radius` of `centre`, nearest first.
    pub fn overlap_sphere(&self, centre: Vec3, radius: f32, out: &mut Vec<Contact>) {
        self.overlap(centre, radius, |f| f & NOT_SOLID == 0, out);
    }

    /// Whether a sphere touches a triangle with any of `flags` (say [`RESET`]).
    pub fn touches(&self, centre: Vec3, radius: f32, flags: u8) -> bool {
        let mut out = Vec::new();
        self.overlap(centre, radius, |f| f & flags != 0, &mut out);
        !out.is_empty()
    }

    fn overlap(&self, centre: Vec3, radius: f32, keep: impl Fn(u8) -> bool, out: &mut Vec<Contact>) {
        out.clear();
        let mut seen = Vec::new();
        let r = Vec2::splat(radius);
        self.grid.for_each(centre.truncate() - r, centre.truncate() + r, |i| {
            if keep(self.tris[i as usize].flags) {
                seen.push(i);
            }
        });
        seen.sort_unstable();
        seen.dedup();
        for i in seen {
            let [a, b, c] = self.corners(i);
            let point = closest_on_triangle(centre, a, b, c);
            let d = centre - point;
            let dist = d.length();
            if dist >= radius {
                continue;
            }
            let normal = if dist > 1e-4 {
                d / dist
            } else {
                let f = (b - a).cross(c - a).normalize();
                if f.dot(d) < 0.0 { -f } else { f }
            };
            out.push(Contact { point, normal, depth: radius - dist, tri: i });
        }
        out.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    }
}

/// Möller–Trumbore, two-sided: `(t, u, v)` with the hit at `a + u·(b − a) + v·(c − a)`.
fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, f32, f32)> {
    let (e1, e2) = (b - a, c - a);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = origin - a;
    let u = s.dot(p) * inv;
    if !(-1e-5..=1.0 + 1e-5).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) * inv;
    if v < -1e-5 || u + v > 1.0 + 1e-5 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t >= 0.0).then_some((t, u, v))
}

/// The point of triangle `abc` closest to `p` (Ericson, *Real-Time Collision Detection* §5.1.5).
fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// A game matrix (row-major, translation in the last row, `p' = p · M`) as a
/// `Mat4` acting on column vectors.
pub fn game_matrix(m: &[[f32; 4]; 4]) -> Mat4 {
    Mat4::from_cols(Vec4::from_array(m[0]), Vec4::from_array(m[1]), Vec4::from_array(m[2]), Vec4::from_array(m[3]))
}

/// The cells along each side of a patch in the game's collision grid
/// (`0x32B1A8`, the fine query: 10 × 10 points, cell centres at
/// (i + 0.5) / 9).
pub const PATCH_CELLS: usize = 9;

/// A patch as the game collides with it: a grid of [`PATCH_CELLS`]² quads,
/// each split along the diagonal from (i + 1, j) to (i, j + 1), with flat
/// face normals.
fn add_patch(b: &mut Builder, p: &Patch, location: u8) {
    let n = PATCH_CELLS;
    let mut positions = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for i in 0..=n {
            let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
            positions.push(Vec3::from(p.eval(u, v)));
        }
    }
    let row = n as u32 + 1;
    let quads = (0..n as u32).flat_map(|j| (0..n as u32).map(move |i| j * row + i));
    let tris = quads.flat_map(|a| [[a, a + 1, a + row], [a + 1, a + row + 1, a + row]]);
    b.add_mesh(&positions, None, tris, (p.header[2] & 0xFFFF) as u16, location, 0);
}

/// The collision world for the loaded locations: every patch as the game's
/// collision grid ([`add_patch`]) and every collision hull placed by its
/// instance, with the rails.
pub fn from_world(w: &World, names: &names::Names) -> CollisionWorld {
    let mut b = Builder::default();
    for (location, p) in &w.patches {
        add_patch(&mut b, p, *location);
    }
    let owners = names::collision_instances(names);
    let collision_names = names.by_id(names::list::COLLISION);
    let instances: std::collections::HashMap<_, _> = w.instances.iter().map(|(loc, i)| (i.id, (*loc, i))).collect();
    for (id, c) in &w.collision {
        let Some(&(location, inst)) = owners.get(id).and_then(|i| instances.get(i)) else { continue };
        let m = game_matrix(&inst.matrix);
        // Stored normals point against `(b − a) × (c − a)`: reverse the winding so
        // the face normal is the outward one, and again if the matrix mirrors.
        let mirrored = glam::Mat3::from_mat4(m).determinant() < 0.0;
        let role = collision_names.get(id).map_or(0, |n| hull_role(n));
        b.source(*id);
        for mesh in &c.meshes {
            let positions: Vec<Vec3> = mesh.vertices.iter().map(|&v| m.transform_point3(Vec3::from(v))).collect();
            let tris = mesh.triangles.iter().map(|t| {
                let [a, b, c] = t.map(u32::from);
                if mirrored { [a, b, c] } else { [a, c, b] }
            });
            b.add_mesh(&positions, None, tris, 0, location, HULL | role);
        }
    }
    let mut world = b.build(800.0);
    world.rails = crate::rail::from_world(w, names);
    world.stalls = crate::rail::from_world_by(w, names, crate::rail::is_stall_spot);
    world
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of two triangles at height `z`, `size` cm on a side, centred on the origin.
    pub(crate) fn plane(z: f32, size: f32) -> Builder {
        let h = size / 2.0;
        let mut b = Builder::default();
        let p = [Vec3::new(-h, -h, z), Vec3::new(h, -h, z), Vec3::new(h, h, z), Vec3::new(-h, h, z)];
        b.add_mesh(&p, None, [[0, 1, 2], [0, 2, 3]], 0, 0, 0);
        b
    }

    #[test]
    fn ray_hits_both_sides() {
        let w = plane(100.0, 1000.0).build(300.0);
        let down = w.raycast(Vec3::new(10.0, 20.0, 500.0), Vec3::NEG_Z, 1000.0).unwrap();
        assert!((down.t - 400.0).abs() < 1e-3 && down.normal.z > 0.99, "{down:?}");
        let up = w.raycast(Vec3::new(10.0, 20.0, -50.0), Vec3::Z, 1000.0).unwrap();
        assert!((up.t - 150.0).abs() < 1e-3 && up.normal.z < -0.99, "{up:?}");
        assert!(w.raycast(Vec3::new(10.0, 20.0, 500.0), Vec3::NEG_Z, 300.0).is_none());
        assert!(w.raycast(Vec3::new(900.0, 20.0, 500.0), Vec3::NEG_Z, 1000.0).is_none());
    }

    #[test]
    fn sphere_contacts_report_depth() {
        let w = plane(0.0, 1000.0).build(300.0);
        let mut out = Vec::new();
        w.overlap_sphere(Vec3::new(0.0, 0.0, 30.0), 40.0, &mut out);
        assert_eq!(out.len(), 2, "both triangles touch the centre's foot");
        assert!((out[0].depth - 10.0).abs() < 1e-3 && out[0].normal.z > 0.99);
        w.overlap_sphere(Vec3::new(0.0, 0.0, 50.0), 40.0, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn hull_roles_from_names() {
        assert_eq!(hull_role("mdl_ARA1_bcvolume_1010_CollideModel_ProgMesh"), TRIGGER);
        assert_eq!(hull_role("mdl_A_ARA1_Unload_0_CollideModel_ProgMesh"), TRIGGER);
        assert_eq!(hull_role("mdl_ARA1_RaceRideState_0_CollideModel_ProgMesh"), TRIGGER);
        assert_eq!(hull_role("mdl_D_challenge_reset_plane_s_1000_CollideModel_ProgMesh"), RESET);
        assert_eq!(hull_role("mdl_DRA4_start_resetplane_1000_CollideModel_ProgMesh"), RESET);
        assert_eq!(hull_role("mdl_DRA4_fencing_collision_1003_CollideModel_ProgMesh"), 0);
        assert_eq!(hull_role("mdl_ARA1_stump_redwood_a_2000_CollideModel_ConvexHull"), 0);
    }

    #[test]
    fn triggers_are_not_solid() {
        let mut b = plane(0.0, 1000.0);
        let p = [Vec3::new(-100.0, 0.0, -100.0), Vec3::new(100.0, 0.0, -100.0), Vec3::new(0.0, 0.0, 400.0)];
        b.add_mesh(&p, None, [[0, 1, 2]], 0, 0, HULL | TRIGGER);
        let w = b.build(300.0);
        let mut out = Vec::new();
        w.overlap_sphere(Vec3::new(0.0, 10.0, 100.0), 40.0, &mut out);
        assert!(out.is_empty());
        assert!(w.touches(Vec3::new(0.0, 10.0, 100.0), 40.0, TRIGGER));
        assert!(!w.touches(Vec3::new(0.0, 10.0, 100.0), 40.0, RESET));
        let hit = w.raycast(Vec3::new(0.0, -100.0, 50.0), Vec3::Y, 500.0);
        assert!(hit.is_none());
    }

    #[test]
    fn triangles_spanning_cells_are_found_everywhere() {
        let w = plane(0.0, 5000.0).build(400.0);
        for x in [-2400.0, -1000.0, 0.0, 1300.0, 2450.0] {
            assert!(w.raycast(Vec3::new(x, x * 0.7, 10.0), Vec3::NEG_Z, 20.0).is_some(), "x = {x}");
        }
    }
}
