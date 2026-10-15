//! The terrain's lists for a frame (`docs/code/render.md`, *What is drawn*
//! and *Terrain: LOD and the Bézier manager*). The view's walk
//! (`world_draw_view_cull` `0x22ADC8`, [`Octree::view_walk`]) keeps the
//! octree's nodes in or across the view; their patches are filed into the
//! patch draw list's two halves, the unclipped and the clipped
//! (`world_take_patches_inside` `0x22A688` for the nodes inside, then
//! `world_cull_patch_lists` `0x22A3F8` with `world_patch_cull` `0x22A118`
//! for those crossing); `world_draw_patch_list` (`0x22C610`) then takes the
//! unclipped and then the clipped, gives each its edge counts
//! (`patch_lod_submit` `0x22C400`, [`Lod::of`]) and hands it to the Bézier
//! manager's four lists (`bezier_man_submit` `0x38ACE0`): every edge 4, 6
//! or 8, or mixed, at most 900, 220, 50 and 75 a frame. **A patch past its
//! list's limit isn't drawn that frame.** The sparkles and the shadow pass
//! go over the same lists.

use glam::Vec3;
use ssx3_formats::world::mesh::Lod;
use ssx3_formats::world::patch::Patch;

use crate::occluder::{Occluders, sphere_inside};
use crate::octree::Octree;
use crate::view::{BoxTest, View, box_test};

/// The four lists' limits (`bezier_man_submit`: `slti` 0x384, 0xDC, 0x32,
/// 0x4B): every edge 4, 6, 8, and mixed.
pub const LIMITS: [usize; 4] = [900, 220, 50, 75];

/// The guard band's clip matrix (`gfx+0x5800`, VU0 qwords 68–71) scales x
/// and y by the viewport's extent over 2,048 (`render_set_projection`
/// `0x376798`): four of the view's half-widths and half-heights for a
/// 512-pixel viewport.
pub const GUARD_BAND: f32 = 4.0;

/// A patch in one of the manager's lists: its index, whether it came from
/// the clipped half, and its edge counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filed {
    pub patch: u32,
    pub clipped: bool,
    pub lod: Lod,
}

/// A frame's lists: the manager's four (all 4, all 6, all 8, mixed) in the
/// order filed; the patches the limits turned away, and those the
/// occluders dropped (in a cell inside one, or by their own sphere), which
/// the port hides; and how many each list was offered.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub lists: [Vec<Filed>; 4],
    pub over: Vec<u32>,
    pub occluded: Vec<u32>,
    pub offered: [usize; 4],
}

impl Lists {
    /// The patches drawn at an edge of 8: the 8 × 8 list and the mixed
    /// patches marked 2 (an edge of 8), the lists `sparkles_draw_all`
    /// (`0x38D4B8`) goes over, in that order.
    pub fn finest(&self) -> impl Iterator<Item = &Filed> {
        self.lists[2].iter().chain(self.lists[3].iter().filter(|f| f.lod.finest()))
    }

    /// The patches drawn from the 8 × 8 and the mixed lists, which the
    /// shadow pass tests (`bezier_patch_shadow_mask` `0x38C558`).
    pub fn shadowed(&self) -> impl Iterator<Item = &Filed> {
        self.lists[2].iter().chain(self.lists[3].iter())
    }
}

/// Which list a patch's counts put it in (`bezier_man_submit`: all four
/// edges equal, by the count; else mixed).
pub fn list_of(lod: Lod) -> usize {
    match lod.uniform() {
        Some(4) => 0,
        Some(6) => 1,
        Some(8) => 2,
        _ => 3,
    }
}

/// An object as the draw test takes it: its box and its sphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub lo: Vec3,
    pub hi: Vec3,
    pub centre: Vec3,
    pub radius: f32,
}

/// A view's draw list of one kind of object (the context's two halves, as
/// `docs/code/render.md`'s table files them): the unclipped, then the
/// clipped, each in the order filed; and those the occluders dropped (in a
/// cell inside one, or by their own sphere).
#[derive(Clone, Debug, PartialEq)]
pub struct DrawList<T> {
    pub unclipped: Vec<T>,
    pub clipped: Vec<T>,
    pub occluded: Vec<T>,
}

impl<T> Default for DrawList<T> {
    fn default() -> Self {
        DrawList { unclipped: Vec::new(), clipped: Vec::new(), occluded: Vec::new() }
    }
}

impl<T: Copy> DrawList<T> {
    /// The order they are drawn in: the unclipped, then the clipped (each
    /// with whether it is clipped).
    pub fn drawn(&self) -> impl Iterator<Item = (T, bool)> + '_ {
        self.unclipped.iter().map(|&k| (k, false)).chain(self.clipped.iter().map(|&k| (k, true)))
    }
}

/// The draw list of the objects in `tree` (its nodes' lists) for `view`,
/// `bounds` giving each object's box and sphere, or none when the draw
/// test's streaming half fails it. The patches' (`world_take_patches_inside`
/// `0x22A688`, then `world_cull_patch_lists` `0x22A3F8` with
/// `world_patch_cull` `0x22A118`) and the instances' (the same walk with the
/// instance draw test `0x229FB8`) are filed alike: first every node inside
/// the view in the walk's order, each object of its list (newest first)
/// taken unless an occluder still on for the node holds its sphere (VU0
/// routine 0xEF0); then every node crossing it, each object through VU0 pair
/// 439 (`0xDB8`): its box outside the view, dropped (1); its sphere inside an
/// occluder still on, dropped (2); the box inside the view (0), or across it
/// but inside the guard band (3), unclipped; across the guard band (4),
/// clipped.
pub fn draw_list<T: Copy>(tree: &Octree<T>, bounds: impl Fn(T) -> Option<Bounds>, view: &View, occluders: &Occluders) -> DrawList<T> {
    let nodes = tree.view_walk(view, occluders);
    let guard = View { tan_x: view.tan_x * GUARD_BAND, tan_y: view.tan_y * GUARD_BAND, ..*view };
    let mut out = DrawList::default();
    let occluded = |b: &Bounds, mask: u8| occluders.volumes.iter().enumerate().any(|(k, v)| mask & 1 << k != 0 && sphere_inside(v, b.centre, b.radius));
    for &(node, mask) in &nodes.inside {
        for &k in tree.list(node) {
            let Some(b) = bounds(k) else { continue };
            if mask != 0 && occluded(&b, mask) {
                out.occluded.push(k);
            } else {
                out.unclipped.push(k);
            }
        }
    }
    for &(node, mask) in &nodes.crossing {
        for &k in tree.list(node) {
            let Some(b) = bounds(k) else { continue };
            let test = box_test(view, b.lo, b.hi);
            if test == BoxTest::Outside {
                continue;
            }
            if mask != 0 && occluded(&b, mask) {
                out.occluded.push(k);
            } else if test == BoxTest::Inside || box_test(&guard, b.lo, b.hi) == BoxTest::Inside {
                out.unclipped.push(k);
            } else {
                out.clipped.push(k);
            }
        }
    }
    for &node in &nodes.occluded {
        out.occluded.extend(tree.subtree(node).into_iter().copied());
    }
    out
}

/// The frame's lists for `view` (the eye the counts are taken from too),
/// over the patch octree `tree` (each node's patch list, `+0x24`), with
/// `patch` the patches by index and `drawn` the draw tests' streaming half
/// (the patch's location active, its leaf page loaded), filed by
/// [`draw_list`] (the patch's box `+0x158`, `+0x164` and sphere `+0x140`).
pub fn file<'a>(tree: &Octree<u32>, patch: impl Fn(u32) -> Option<&'a Patch>, drawn: impl Fn(&Patch) -> bool, view: &View, occluders: &Occluders) -> Lists {
    let eye = view.eye.to_array();
    file_with(tree, patch, drawn, view, occluders, |p| Lod::of(p, eye), LIMITS)
}

/// [`file`] with each patch's counts from `lod` and the lists' `limits`
/// in place of the game's ([`Lod::of`] at the view's eye, [`LIMITS`]): the
/// `far-detail` mod's seam.
pub fn file_with<'a>(
    tree: &Octree<u32>,
    patch: impl Fn(u32) -> Option<&'a Patch>,
    drawn: impl Fn(&Patch) -> bool,
    view: &View,
    occluders: &Occluders,
    lod: impl Fn(&Patch) -> Lod,
    limits: [usize; 4],
) -> Lists {
    let bounds = |k: u32| {
        let p = patch(k).filter(|p| drawn(p))?;
        Some(Bounds { lo: Vec3::from(p.bounds_min), hi: Vec3::from(p.bounds_max), centre: Vec3::new(p.sphere[0], p.sphere[1], p.sphere[2]), radius: p.sphere[3] })
    };
    let filed = draw_list(tree, bounds, view, occluders);
    let mut out = Lists { occluded: filed.occluded.clone(), ..Lists::default() };
    // `world_draw_patch_list`: the unclipped, then the clipped.
    for (k, clipped) in filed.drawn() {
        let Some(p) = patch(k) else { continue };
        let lod = lod(p);
        let l = list_of(lod);
        out.offered[l] += 1;
        if out.lists[l].len() < limits[l] {
            out.lists[l].push(Filed { patch: k, clipped, lod });
        } else {
            out.over.push(k);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::occluder::Curtain;
    use glam::Vec4;

    /// A flat patch 10 m square with its lower corner at `at`.
    fn patch(at: Vec3) -> Patch {
        let c = [at, at + Vec3::new(1000.0, 0.0, 0.0), at + Vec3::new(0.0, 1000.0, 0.0), at + Vec3::new(1000.0, 1000.0, 0.0)];
        let mid = at + Vec3::new(500.0, 500.0, 0.0);
        Patch {
            header: [0; 4],
            lightmap_rect: [0.0; 4],
            uvs: [[0.0; 2]; 4],
            coeffs: [[0.0; 3]; 16],
            sphere: [mid.x, mid.y, mid.z, 708.0],
            bounds_min: at.to_array(),
            bounds_max: (at + Vec3::new(1000.0, 1000.0, 0.0)).to_array(),
            corners: c.map(|v| v.to_array()),
            texture: 0,
            lightmap: 0,
            tail: [0; 6],
            id: 0,
            stream: (0, 0),
        }
    }

    fn view(eye: Vec3) -> View {
        View { eye, right: Vec3::X, up: Vec3::Z, forward: Vec3::Y, tan_x: 1.0, tan_y: 0.75, near: 10.0, far: 30000.0 }
    }

    fn tree(patches: &[Patch]) -> Octree<u32> {
        let mut t = Octree::default();
        for (k, p) in patches.iter().enumerate() {
            t.insert(Vec3::from(p.bounds_min), Vec3::from(p.bounds_max), k as u32);
        }
        t
    }

    #[test]
    fn far_patches_fill_the_coarsest_list_up_to_its_limit() {
        // 30 × 40 patches 200 m and more ahead, all at 4 × 4.
        let patches: Vec<Patch> = (0..1200).map(|k| patch(Vec3::new((k % 30) as f32 * 1000.0 - 15000.0, 20000.0 + (k / 30) as f32 * 200.0, -500.0))).collect();
        let t = tree(&patches);
        let lists = file(&t, |k| patches.get(k as usize), |_| true, &view(Vec3::new(0.0, 0.0, 0.0)), &Occluders::default());
        assert_eq!(lists.lists[0].len(), 900);
        assert_eq!(lists.over.len() + 900, lists.offered[0]);
        assert!(lists.lists[1..].iter().all(Vec::is_empty));
    }

    #[test]
    fn near_patches_go_to_the_finer_lists_and_behind_the_eye_nowhere() {
        let patches = vec![patch(Vec3::new(-500.0, 500.0, -100.0)), patch(Vec3::new(-500.0, 6000.0, -100.0)), patch(Vec3::new(-500.0, -5000.0, -100.0))];
        let t = tree(&patches);
        let lists = file(&t, |k| patches.get(k as usize), |_| true, &view(Vec3::ZERO), &Occluders::default());
        let all: Vec<u32> = lists.lists.iter().flatten().map(|f| f.patch).collect();
        assert!(all.contains(&0) && all.contains(&1) && !all.contains(&2));
        assert_eq!(lists.finest().count(), lists.lists[2].len() + lists.lists[3].iter().filter(|f| f.lod.finest()).count());
    }

    #[test]
    fn a_curtain_drops_the_patches_behind_it() {
        // A curtain across y = 3000 from x −5000 to 5000, z −2000 to 2000,
        // facing the eye's way (the eye on its back).
        let corners = [Vec3::new(-5000.0, 3000.0, -2000.0), Vec3::new(5000.0, 3000.0, -2000.0), Vec3::new(5000.0, 3000.0, 2000.0), Vec3::new(-5000.0, 3000.0, 2000.0)];
        let c = Curtain { sphere: Vec4::new(0.0, 3000.0, 0.0, 5400.0), corners, plane: Vec4::new(0.0, 1.0, 0.0, -3000.0), lo: Vec3::new(-5000.0, 3000.0, -2000.0), hi: Vec3::new(5000.0, 3000.0, 2000.0) };
        let v = view(Vec3::new(0.0, 0.0, 0.0));
        let occ = Occluders::select(&[c], &v, Vec3::splat(-1.0e6), Vec3::splat(1.0e6));
        assert_eq!(occ.volumes.len(), 1);
        let patches = vec![patch(Vec3::new(-500.0, 500.0, -100.0)), patch(Vec3::new(-500.0, 8000.0, -100.0))];
        let t = tree(&patches);
        let lists = file(&t, |k| patches.get(k as usize), |_| true, &v, &occ);
        let all: Vec<u32> = lists.lists.iter().flatten().map(|f| f.patch).collect();
        assert_eq!(all, vec![0]);
        assert_eq!(lists.occluded, vec![1]);
    }
}
