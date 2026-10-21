//! The world's octree (`docs/code/world.md`, *The octree*) as the near sets
//! read it: the lights' list. Every object the loader places in the octree
//! goes into a cell by its box (`octree_key` `0x3289F0`); the near-set walks
//! (`0x330F18` for a lit instance's overlap box, `world_collect_near`
//! `0x332880` for a rider's) take every object on the third list (`+0x28`:
//! the lights, particle instances, halos, spline segments, triggers) of
//! each node they visit, without testing the object itself. So a light is
//! near a box when its cell, grown by 0.2 of its side all round, meets it,
//! whatever the light's own reach.
//!
//! The game keeps one octree for every object; the port files each kind in
//! a tree of its own, each under the roots everything the loader files
//! grows ([`world_roots`], [`Octree::with_roots`]), so that every kind's
//! cells, nodes and walks are those of the one tree.
//!
//! `ssx3-audio`'s sound triggers keep their own copy of the key
//! (`wtrig.rs`).

use glam::Vec3;

use crate::occluder::{Occluders, SphereTest, sphere_test};
use crate::view::{BoxTest, View, box_test};

/// What a cell grows by, of its side, on every face: the key's
/// (gp−0x2DFC), the cell test's (gp−0x2E04) and the walkers' (gp−0x2D48 …
/// gp−0x2D34), all 0.2.
const MARGIN: f32 = 0.2;

/// `octree_key`'s level: the exponent of this × the box's largest extent
/// (gp−0x2E00, 0x3F36DB6E).
const KEY_SCALE: f32 = 0.714_285_73;

/// No cell below this level (2,048 cm a side).
pub const MIN_LEVEL: i32 = 11;

/// A cell: its level (2^level cm a side) and its place on the grid of that
/// level (`[level, x, y, z]`, as a root holds it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Key {
    pub level: i32,
    pub cell: [i32; 3],
}

/// 2^level as the game makes it (the exponent's bits).
fn side(level: i32) -> f32 {
    f32::from_bits(((level + 127) as u32) << 23)
}

/// ⌊q⌋ as the game takes it: truncated, one less when that's above.
fn floor(q: f32) -> i32 {
    let i = q as i32;
    if q < i as f32 { i - 1 } else { i }
}

/// `octree_key` (`0x3289F0`): the cell of the box `lo`–`hi`, its level the
/// exponent of 0.7143 × the box's largest extent (at least 11), then up a
/// level while the box doesn't fit the cell grown by 0.2 a side.
pub fn key(lo: Vec3, hi: Vec3) -> Key {
    let ext = hi - lo;
    let centre = lo + ext * 0.5;
    let mut m = ext.y;
    if m <= ext.x {
        m = ext.x;
    }
    if m < ext.z {
        m = ext.z;
    }
    let level = ((((m * KEY_SCALE).to_bits() >> 23) & 0xFF) as i32 - 127).max(MIN_LEVEL);
    let s = side(level);
    let mut k = Key { level, cell: [floor(centre.x / s), floor(centre.y / s), floor(centre.z / s)] };
    loop {
        let s = side(k.level);
        let fits = (0..3).all(|a| (k.cell[a] as f32 - MARGIN) * s <= lo[a] && hi[a] <= ((k.cell[a] + 1) as f32 + MARGIN) * s);
        if fits {
            return k;
        }
        k.level += 1;
        k.cell = k.cell.map(|c| c >> 1);
    }
}

/// A child's slot in its parent: bit 2 its x, bit 1 its y, bit 0 its z
/// (the low bit of each coordinate).
fn slot(cell: [i32; 3]) -> usize {
    (((cell[0] & 1) << 2) | ((cell[1] & 1) << 1) | (cell[2] & 1)) as usize
}

/// What the cell test makes of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Cell {
    /// Taken whole, with everything below it.
    Inside,
    /// Walked: its children tested in turn.
    Crossing,
    Outside,
}

/// The cell test (`0x327E28`) of `key` against the box `lo`–`hi`: outside
/// when the box ends before the cell grown by 0.2 a side begins, or begins
/// after it ends; crossing when the box reaches past the cell's far side on
/// any axis, or starts before it on x or y; else inside. The inside case
/// compares the box's start with the cell's far side, not its near one (and
/// z's not at all), so only a box flat at the cell's far corner is ever
/// inside: the walks go through their crossing branch.
pub fn cell_test(key: Key, lo: Vec3, hi: Vec3) -> Cell {
    let s = side(key.level);
    let near = key.cell.map(|c| (c as f32 - MARGIN) * s);
    let far = key.cell.map(|c| ((c + 1) as f32 + MARGIN) * s);
    if (0..3).any(|a| hi[a] < near[a]) || (0..3).any(|a| far[a] < lo[a]) {
        return Cell::Outside;
    }
    if (0..3).any(|a| far[a] < hi[a]) || lo.x < far[0] || lo.y < far[1] {
        return Cell::Crossing;
    }
    Cell::Inside
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Node<T> {
    children: [Option<usize>; 8],
    /// The third list (`+0x28`), oldest first (each insert goes to its
    /// head).
    others: Vec<T>,
}

impl<T> Node<T> {
    fn new() -> Self {
        Node { children: [None; 8], others: Vec::new() }
    }
}

/// One of the eight roots (0x14 bytes: the level, the cell, the node).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
struct Root {
    key: Key,
    node: usize,
}

/// The order the walkers visit a crossing node's children (`0x339060`,
/// `0x33B210`): by the slot's bits, z changing first, then y, then x, each
/// step one bit.
const WALK: [usize; 8] = [0, 1, 3, 2, 6, 7, 5, 4];

/// The octree's roots and nodes, holding the objects of its third list.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Octree<T> {
    roots: [Option<Root>; 8],
    nodes: Vec<Node<T>>,
}

impl<T> Default for Octree<T> {
    fn default() -> Self {
        Octree { roots: [None; 8], nodes: Vec::new() }
    }
}

impl<T> Octree<T> {
    fn node(&mut self) -> usize {
        self.nodes.push(Node::new());
        self.nodes.len() - 1
    }

    /// `octree_insert` (`0x3286E8`, `octree_insert_descend` `0x328128`) of
    /// `item` on the third list by the box `lo`–`hi`: into the root of its
    /// cell's octant (4 × (x < 0) + 2 × (y < 0) + (z < 0)); an empty root
    /// takes the cell, a root that doesn't hold it grows a level at a time
    /// (its node becoming a child of a new one); then down to the cell,
    /// making the nodes on the way, and onto the head of its list.
    pub fn insert(&mut self, lo: Vec3, hi: Vec3, item: T) {
        let at = self.make_cell(lo, hi);
        self.nodes[at].others.push(item);
    }

    /// The nodes [`Self::insert`] makes for the box `lo`–`hi`, without an
    /// object on its cell's list (for a tree that holds one kind of object
    /// grown as the game's is by the others): the cell's node.
    pub fn make_cell(&mut self, lo: Vec3, hi: Vec3) -> usize {
        let k = key(lo, hi);
        let r = 4 * usize::from(k.cell[0] < 0) + 2 * usize::from(k.cell[1] < 0) + usize::from(k.cell[2] < 0);
        let mut root = match self.roots[r] {
            Some(root) => root,
            None => Root { key: k, node: self.node() },
        };
        let holds = |root: &Key| root.level >= k.level && (0..3).all(|a| k.cell[a] >> (root.level - k.level) == root.cell[a]);
        while !holds(&root.key) {
            let up = self.node();
            self.nodes[up].children[slot(root.key.cell)] = Some(root.node);
            root = Root { key: Key { level: root.key.level + 1, cell: root.key.cell.map(|c| c >> 1) }, node: up };
        }
        self.roots[r] = Some(root);
        let mut at = root.node;
        for level in (k.level..root.key.level).rev() {
            let cell = k.cell.map(|c| c >> (level - k.level));
            let s = slot(cell);
            at = match self.nodes[at].children[s] {
                Some(child) => child,
                None => {
                    let child = self.node();
                    self.nodes[at].children[s] = Some(child);
                    child
                }
            };
        }
        at
    }

    /// The key of the root whose octant holds `k` (the cell of the walk's
    /// start for an object filed at `k`), if that root has been made.
    pub fn root_of(&self, k: Key) -> Option<Key> {
        let r = 4 * usize::from(k.cell[0] < 0) + 2 * usize::from(k.cell[1] < 0) + usize::from(k.cell[2] < 0);
        self.roots[r].map(|root| root.key)
    }

    /// The near set's third list for the box `lo`–`hi` (`0x330F18`, and the
    /// same list of `world_collect_near` `0x332880`), in the order the walk
    /// takes them: the roots in turn by the cell test ([`cell_test`]), a
    /// node inside taken whole ([`Self::take_all`]), a crossing one walked
    /// ([`Self::walk`]). Nothing is tested against the box but cells, and
    /// the count is not held to the list's room (512).
    pub fn near(&self, lo: Vec3, hi: Vec3) -> Vec<&T> {
        let mut out = Vec::new();
        for root in self.roots.iter().flatten() {
            match cell_test(root.key, lo, hi) {
                Cell::Inside => self.take_all(root.node, &mut out),
                Cell::Crossing => self.walk(root.node, root.key, lo, hi, &mut out),
                Cell::Outside => {}
            }
        }
        out
    }

    /// `0x3405E0` (and `0x340888`'s third list): a node's list, newest
    /// first, then each child's whole subtree in slot order.
    fn take_all<'a>(&'a self, node: usize, out: &mut Vec<&'a T>) {
        let n = &self.nodes[node];
        out.extend(n.others.iter().rev());
        for child in n.children.iter().flatten() {
            self.take_all(*child, out);
        }
    }

    /// `0x339060` (and `0x33B210`'s third list): a crossing node's list,
    /// newest first; below level 11, each child (in [`WALK`] order) whose
    /// cell grown by 0.2 a side meets the box strictly on all three axes,
    /// taken whole when the grown cell lies strictly inside the box on all
    /// three, else walked.
    fn walk<'a>(&'a self, node: usize, key: Key, lo: Vec3, hi: Vec3, out: &mut Vec<&'a T>) {
        let n = &self.nodes[node];
        out.extend(n.others.iter().rev());
        if key.level == MIN_LEVEL {
            return;
        }
        let s = side(key.level - 1);
        // Per axis and half (0 the low child, 1 the high): meets, inside.
        let mut meets = [[false; 2]; 3];
        let mut inside = [[false; 2]; 3];
        for a in 0..3 {
            for (h, (m, i)) in meets[a].iter_mut().zip(&mut inside[a]).enumerate() {
                let c = key.cell[a] * 2 + h as i32;
                let near = (c as f32 - MARGIN) * s;
                let far = ((c + 1) as f32 + MARGIN) * s;
                *m = lo[a] < far && near < hi[a];
                *i = lo[a] < near && far < hi[a];
            }
        }
        for slot in WALK {
            let Some(child) = n.children[slot] else { continue };
            let bits = [slot >> 2 & 1, slot >> 1 & 1, slot & 1];
            if !(0..3).all(|a| meets[a][bits[a]]) {
                continue;
            }
            if (0..3).all(|a| inside[a][bits[a]]) {
                self.take_all(child, out);
            } else {
                let cell = std::array::from_fn(|a| key.cell[a] * 2 + bits[a] as i32);
                self.walk(child, Key { level: key.level - 1, cell }, lo, hi, out);
            }
        }
    }
}

/// The order the near walks (`world_collect_near` `0x332880` down
/// `octree_walk_near` `0x33B210`, and the world queries' walkers) reach the
/// nodes of cells `a` and `b`: the roots in turn (0 to 7, by the cell's
/// octant), then down each root a node before its children, the children in
/// [`WALK`] order. Equal for one cell; a node's own list is then newest
/// first. (The walks' "wholly inside" branch, which takes the children in
/// slot order, needs a box holding a whole grown cell of 2,048 cm or more:
/// no query's.)
pub fn walk_cmp(a: Key, b: Key) -> std::cmp::Ordering {
    let (oa, ob) = (octant(a), octant(b));
    if oa != ob {
        return oa.cmp(&ob);
    }
    let up = |k: Key, level: i32| k.cell.map(|c| c >> (level - k.level).min(31));
    let top = a.level.max(b.level);
    if up(a, top) == up(b, top) {
        // One holds the other: the higher first.
        return b.level.cmp(&a.level);
    }
    let mut m = top + 1;
    while up(a, m) != up(b, m) && m < 62 {
        m += 1;
    }
    let rank = |k: Key| WALK.iter().position(|&w| w == slot(up(k, m - 1))).unwrap_or(8);
    rank(a).cmp(&rank(b))
}

/// The order the view's walk visits a node's children (`world_octree_cull`
/// `0x22A820`, unrolled): x changing first, then y, then z, each step one
/// bit (slots by [`slot`]'s bits: x 4, y 2, z 1).
const VIEW_WALK: [usize; 8] = [0, 4, 6, 2, 3, 7, 5, 1];

/// The nodes the view's walk keeps (`world_draw_view_cull` `0x22ADC8`):
/// those wholly inside the view (the context's `+0x98`, also every node
/// below one) and those crossing it (`+0x109C`), each in the order the walk
/// filed it with the occluders still tested for it (bit k: volume k); and
/// the nodes an occluder dropped (with all below them).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ViewNodes {
    pub inside: Vec<(usize, u8)>,
    pub crossing: Vec<(usize, u8)>,
    pub occluded: Vec<usize>,
}

impl<T> Octree<T> {
    /// The view's walk (`world_draw_view_cull` `0x22ADC8` down each root in
    /// turn, 0 to 7, with `world_octree_cull` `0x22A820`).
    pub fn view_walk(&self, view: &View, occluders: &Occluders) -> ViewNodes {
        let mut out = ViewNodes::default();
        let mask = ((1_u32 << occluders.volumes.len()) - 1) as u8;
        for root in self.roots.iter().flatten() {
            self.view_cell(root.node, root.key, false, mask, view, occluders, &mut out);
        }
        out
    }

    /// `world_octree_cull` for one cell. Under a cell wholly inside the
    /// view the box test is skipped (inside); else the cell's box grown by
    /// 0.2 a side ((cell − 0.2) × side … (cell + 1.2) × side, `0x441D30`,
    /// `0x441D40`) goes through the view's clip matrix (VU0 routine 174,
    /// [`box_test`]): outside, nothing below is visited. Then each occluder
    /// still on tests the cell's sphere (its middle, side × 1.2124355,
    /// routine 297): inside one, the cell and all below it are dropped;
    /// wholly outside one, that one is off for the cell and below. The cell
    /// goes on the inside or crossing list, then down to its children in
    /// [`VIEW_WALK`] order, to level 11.
    #[allow(clippy::too_many_arguments)]
    fn view_cell(&self, node: usize, key: Key, inside: bool, mut mask: u8, view: &View, occluders: &Occluders, out: &mut ViewNodes) {
        let s = side(key.level);
        let verdict = if inside {
            BoxTest::Inside
        } else {
            let at = Vec3::new(key.cell[0] as f32 * s, key.cell[1] as f32 * s, key.cell[2] as f32 * s);
            box_test(view, at + Vec3::splat(-MARGIN * s), at + Vec3::splat((1.0 + MARGIN) * s))
        };
        if verdict == BoxTest::Outside {
            return;
        }
        if mask != 0 {
            let middle = Vec3::new((key.cell[0] as f32 + 0.5) * s, (key.cell[1] as f32 + 0.5) * s, (key.cell[2] as f32 + 0.5) * s);
            let r = s * crate::occluder::cell_radius();
            for (k, v) in occluders.volumes.iter().enumerate() {
                if mask & 1 << k == 0 {
                    continue;
                }
                match sphere_test(v, middle, r) {
                    SphereTest::Inside => {
                        out.occluded.push(node);
                        return;
                    }
                    SphereTest::Outside => mask &= !(1 << k),
                    SphereTest::Crossing => {}
                }
            }
        }
        let inside = verdict == BoxTest::Inside;
        if inside { &mut out.inside } else { &mut out.crossing }.push((node, mask));
        if key.level == MIN_LEVEL {
            return;
        }
        for slot in VIEW_WALK {
            let Some(child) = self.nodes[node].children[slot] else { continue };
            let bits = [slot >> 2 & 1, slot >> 1 & 1, slot & 1];
            let cell = std::array::from_fn(|a| key.cell[a] * 2 + bits[a] as i32);
            self.view_cell(child, Key { level: key.level - 1, cell }, inside, mask, view, occluders, out);
        }
    }

    /// Every node's list put in the order the inserts by ascending `key`
    /// would have left it: the greatest key at the head.
    pub fn order_lists_by<K: Ord>(&mut self, key: impl Fn(&T) -> K) {
        for n in self.nodes.iter_mut().filter(|n| n.others.len() > 1) {
            n.others.sort_by_key(&key);
        }
    }

    /// A node's list, newest first (its order linked from the head).
    pub fn list(&self, node: usize) -> impl Iterator<Item = &T> {
        self.nodes[node].others.iter().rev()
    }

    /// Every entry of a node and the nodes below it.
    pub fn subtree(&self, node: usize) -> Vec<&T> {
        let mut out = Vec::new();
        self.take_all(node, &mut out);
        out
    }
}

/// The eight roots' cells of an octree (none for an empty octant).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Roots([Option<Key>; 8]);

impl Roots {
    /// The roots `octree_insert` grows for every box of `boxes` (in any
    /// order: each root ends as the lowest cell, at a level no less than
    /// any of its keys', that holds them all).
    pub fn of(boxes: impl IntoIterator<Item = (Vec3, Vec3)>) -> Self {
        let mut tree: Octree<()> = Octree::default();
        for (lo, hi) in boxes {
            tree.make_cell(lo, hi);
        }
        tree.roots()
    }

    /// These roots grown as `octree_insert` grows them for every box of
    /// `boxes` (a block streamed in later; none ever shrinks, as
    /// `octree_remove`, `0x327F80`, never frees a root).
    pub fn grown(&self, boxes: impl IntoIterator<Item = (Vec3, Vec3)>) -> Self {
        let mut tree: Octree<()> = Octree::with_roots(self);
        for (lo, hi) in boxes {
            tree.make_cell(lo, hi);
        }
        tree.roots()
    }

    /// The key of the root whose octant holds `k`, if it has one.
    pub fn root_of(&self, k: Key) -> Option<Key> {
        self.0[octant(k)]
    }
}

/// The root slot of a cell's octant: 4 × (x < 0) + 2 × (y < 0) + (z < 0).
fn octant(k: Key) -> usize {
    4 * usize::from(k.cell[0] < 0) + 2 * usize::from(k.cell[1] < 0) + usize::from(k.cell[2] < 0)
}

impl<T> Octree<T> {
    /// Its roots' cells.
    pub fn roots(&self) -> Roots {
        Roots(self.roots.map(|r| r.map(|r| r.key)))
    }

    /// An empty octree with the roots `roots` (their nodes made, empty):
    /// one kind of object filed into the world's one octree, whose roots
    /// everything else filed has grown ([`world_roots`]). A walk finds
    /// nothing in the nodes the other objects alone would have made.
    pub fn with_roots(roots: &Roots) -> Self {
        let mut t = Octree::default();
        for (slot, key) in roots.0.iter().enumerate() {
            if let Some(key) = *key {
                let node = t.node();
                t.roots[slot] = Some(Root { key, node });
            }
        }
        t
    }
}

/// Every box the world's loaded blocks file in its one octree, in load
/// order (`octree_insert`'s callers, [world.md](../../../docs/code/world.md),
/// *The octree*; `chunkresolve_block_loaded` `0x3AA9B8`'s kinds): the
/// patches (type 1, `+0x158`–`+0x16C`), the instances (type 0, `+0x60`–
/// `+0x74`), the particle instances (kind 5, `+0x68`–`+0x7C`), the placed
/// lights (kind 6: spots and points without flag 0x100, `+0x44`–`+0x58`),
/// the halos (kind 7: the position ± the glow's size by kind, `0x2E2510`),
/// the spline segments (kind 8, `+0x6C`–`+0x80`), the sound triggers with a
/// volume and an instance (`wtrig_insert` `0x2B7040`: their volumes' box
/// about the instance) and the camera triggers live in play
/// (`cam_triggers_set_modes(2)` `0x16CFB8`: mode bit 1, their position ±
/// the largest of their scales). What the scripts file at run time (the
/// RailModifiers, MultiSplineModifiers, FlexRails and spline rails) isn't
/// among them.
pub fn world_boxes(w: &ssx3_formats::world::World) -> Vec<(Vec3, Vec3)> {
    world_boxes_in(w, |_| true)
}

/// [`world_boxes`] of the locations `keep` takes.
pub fn world_boxes_in(w: &ssx3_formats::world::World, keep: impl Fn(u8) -> bool) -> Vec<(Vec3, Vec3)> {
    world_boxes_by_location(w).into_iter().filter(|(l, _)| keep(*l)).map(|(_, b)| b).collect()
}

/// [`world_boxes`], each with the location whose block files it.
pub fn world_boxes_by_location(w: &ssx3_formats::world::World) -> Vec<(u8, (Vec3, Vec3))> {
    let v = Vec3::from;
    let mut out = Vec::new();
    out.extend(w.patches.iter().map(|(l, p)| (*l, (v(p.bounds_min), v(p.bounds_max)))));
    out.extend(w.instances.iter().map(|(l, i)| (*l, (v(i.bounds.0), v(i.bounds.1)))));
    out.extend(w.particle_instances.iter().map(|(l, p)| (*l, (v(p.bounds.0), v(p.bounds.1)))));
    out.extend(w.lights.iter().filter(|(_, x)| crate::light::placed(x)).map(|(l, x)| (*l, (v(x.bounds[0]), v(x.bounds[1])))));
    out.extend(w.halos.iter().map(|(l, h)| {
        let size = crate::lens::glow_kind(h.flags).map_or(0.0, |k| k.size);
        (*l, (v(h.position) - Vec3::splat(size), v(h.position) + Vec3::splat(size)))
    }));
    for (l, _, s) in &w.splines {
        out.extend(s.segments.iter().map(|seg| (*l, (v(seg.bounds.0), v(seg.bounds.1)))));
    }
    let places: std::collections::HashMap<ssx3_formats::world::model::ObjectId, [f32; 3]> = w.instances.iter().map(|(_, i)| (i.id, [i.matrix[3][0], i.matrix[3][1], i.matrix[3][2]])).collect();
    for (l, t) in &w.sound_triggers {
        for e in t.entries.iter().filter(|e| !e.volumes.is_empty()) {
            if let Some(at) = e.instance.and_then(|i| places.get(&i)) {
                let (lo, hi) = ssx3_formats::world::sndtrig::bounds_about(&e.volumes, *at);
                out.push((*l, (v(lo), v(hi))));
            }
        }
    }
    for (l, t) in &w.camera_triggers {
        for trig in t.triggers.iter().filter(|t| t.modes & 2 != 0) {
            let (pos, k) = (v(trig.volume.at.pos), trig.volume.at.scale);
            // The largest scale (`0x173230`).
            let r = if k[1] < k[0] {
                if k[2] < k[0] { k[0] } else { k[2] }
            } else if k[2] < k[1] {
                k[1]
            } else {
                k[2]
            };
            out.push((*l, (pos - Vec3::splat(r), pos + Vec3::splat(r))));
        }
    }
    out
}

/// The roots of the world's one octree ([`world_boxes`]).
pub fn world_roots(w: &ssx3_formats::world::World) -> Roots {
    Roots::of(world_boxes(w))
}

/// The roots as the locations `keep` takes make them: the octree holds only
/// what the blocks in memory filed (`octree_insert` grows a root as each
/// arrives; `octree_remove`, `0x327F80`, frees emptied nodes below a root
/// but never a root, so they grow and don't shrink).
pub fn world_roots_in(w: &ssx3_formats::world::World, keep: impl Fn(u8) -> bool) -> Roots {
    Roots::of(world_boxes_in(w, keep))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(at: Vec3, r: f32) -> (Vec3, Vec3) {
        (at - Vec3::splat(r), at + Vec3::splat(r))
    }

    #[test]
    fn keys() {
        // The smallest cells are 2,048 cm; a box straddling a cell's side
        // rises until the grown cell holds it.
        assert_eq!(key(Vec3::splat(-16_600.0), Vec3::splat(16_600.0)), Key { level: 17, cell: [0, 0, 0] });
        let (lo, hi) = cube(Vec3::new(1050.0, 1050.0, 1050.0), 50.0);
        assert_eq!(key(lo, hi), Key { level: 11, cell: [0, 0, 0] });
        let (lo, hi) = cube(Vec3::new(-100.0, 3000.0, 100.0), 300.0);
        assert_eq!(key(lo, hi), Key { level: 11, cell: [-1, 1, 0] });
    }

    #[test]
    fn the_cell_test_never_finds_a_real_box_inside() {
        let k = Key { level: 11, cell: [0, 0, 0] };
        assert_eq!(cell_test(k, Vec3::splat(-1.0e6), Vec3::splat(1.0e6)), Cell::Crossing);
        assert_eq!(cell_test(k, Vec3::splat(100.0), Vec3::splat(200.0)), Cell::Crossing);
        assert_eq!(cell_test(k, Vec3::splat(3000.0), Vec3::splat(4000.0)), Cell::Outside);
        // A box flat at the grown cell's far corner.
        let far = (1.0 + MARGIN) * 2048.0;
        assert_eq!(cell_test(k, Vec3::new(far, far, 0.0), Vec3::new(far, far, 0.0)), Cell::Inside);
    }

    #[test]
    fn a_light_is_near_when_its_grown_cell_meets_the_box() {
        let mut o = Octree::default();
        // Two small lights in neighbouring level-11 cells, one big one.
        let (lo, hi) = cube(Vec3::new(1000.0, 1000.0, 1000.0), 100.0);
        o.insert(lo, hi, 'a');
        let (lo, hi) = cube(Vec3::new(3000.0, 1000.0, 1000.0), 100.0);
        o.insert(lo, hi, 'b');
        let (lo, hi) = cube(Vec3::new(1000.0, 1000.0, 1000.0), 5000.0);
        o.insert(lo, hi, 'c');
        // Near a: b's cell (2048–4096 grown to 1638–4506) is reached too,
        // though b's own box is 2 km away.
        let (lo, hi) = cube(Vec3::new(1000.0, 1000.0, 1000.0), 1000.0);
        assert_eq!(o.near(lo, hi), vec![&'c', &'a', &'b']);
        // Past b's grown cell, only the big one.
        let (lo, hi) = cube(Vec3::new(6000.0, 1000.0, 1000.0), 1000.0);
        assert_eq!(o.near(lo, hi), vec![&'c']);
    }

    #[test]
    fn walk_cmp_orders_cells_as_the_walk_reaches_them() {
        // Boxes spread over a few cells of two octants and three levels;
        // what a box reaches the walk lists in `walk_cmp`'s order (newest
        // first within a cell).
        let mut o = Octree::default();
        let mut boxes = Vec::new();
        let cubes = [(1000.0, 1000.0, 1000.0, 50.0), (3000.0, 1000.0, 1000.0, 50.0), (1000.0, 3000.0, 5000.0, 50.0), (5000.0, 5000.0, 1000.0, 50.0), (1000.0, 1000.0, 1000.0, 3000.0), (-1000.0, 1000.0, 1000.0, 50.0), (3000.0, 3000.0, 3000.0, 1500.0), (1000.0, 1000.0, 1000.0, 40.0), (7000.0, 1000.0, 3000.0, 50.0)];
        for (n, &(x, y, z, r)) in cubes.iter().enumerate() {
            let (lo, hi) = cube(Vec3::new(x, y, z), r);
            o.insert(lo, hi, n);
            boxes.push(key(lo, hi));
        }
        // Thin in z, so that no grown cell lies wholly inside it (the
        // walkers' take-all branch).
        let (lo, hi) = (Vec3::new(-2000.0, 0.0, 950.0), Vec3::new(8000.0, 6000.0, 1050.0));
        let walked: Vec<usize> = o.near(lo, hi).into_iter().copied().collect();
        assert!(walked.len() >= 6);
        let mut sorted = walked.clone();
        sorted.sort_by(|&a, &b| walk_cmp(boxes[a], boxes[b]).then(b.cmp(&a)));
        assert_eq!(walked, sorted);
    }

    #[test]
    fn a_node_lists_its_newest_first_and_octants_go_in_turn() {
        let mut o = Octree::default();
        let (lo, hi) = cube(Vec3::new(500.0, 500.0, 500.0), 10.0);
        o.insert(lo, hi, 1);
        o.insert(lo, hi, 2);
        let (lo, hi) = cube(Vec3::new(-500.0, 500.0, 500.0), 10.0);
        o.insert(lo, hi, 3);
        let (lo, hi) = cube(Vec3::new(0.0, 500.0, 500.0), 1000.0);
        assert_eq!(o.near(lo, hi), vec![&2, &1, &3]);
    }

    #[test]
    fn a_root_grows_to_hold_a_far_cell() {
        let mut o = Octree::default();
        let (lo, hi) = cube(Vec3::new(1000.0, 1000.0, 1000.0), 10.0);
        o.insert(lo, hi, 'a');
        let (lo, hi) = cube(Vec3::new(100_000.0, 1000.0, 1000.0), 10.0);
        o.insert(lo, hi, 'b');
        let root = o.roots[0].unwrap();
        // 100,000 cm is cell 48 at level 11: the common cell is at level 17.
        assert_eq!(root.key, Key { level: 17, cell: [0, 0, 0] });
        let (lo, hi) = cube(Vec3::new(100_000.0, 1000.0, 1000.0), 1000.0);
        assert_eq!(o.near(lo, hi), vec![&'b']);
        let (lo, hi) = cube(Vec3::new(1000.0, 1000.0, 1000.0), 1000.0);
        assert_eq!(o.near(lo, hi), vec![&'a']);
    }

    #[test]
    fn one_kind_under_the_shared_roots_is_filed_as_in_one_tree() {
        // A light filed alone takes its own cell as the root; under the
        // roots another object grew it is filed lower down, as when both
        // share one tree.
        let near = cube(Vec3::new(1000.0, 1000.0, 1000.0), 10.0);
        let far = cube(Vec3::new(100_000.0, 1000.0, 1000.0), 10.0);
        let roots = Roots::of([near, far]);
        assert_eq!(roots.root_of(key(near.0, near.1)), Some(Key { level: 17, cell: [0, 0, 0] }));
        let mut shared = Octree::with_roots(&roots);
        shared.insert(near.0, near.1, 'a');
        let mut both = Octree::default();
        both.insert(far.0, far.1, 'x');
        both.insert(near.0, near.1, 'a');
        assert_eq!(shared.roots(), both.roots());
        let (lo, hi) = cube(Vec3::new(1000.0, 1000.0, 1000.0), 1000.0);
        assert_eq!(shared.near(lo, hi), vec![&'a']);
        assert_eq!(both.near(lo, hi), vec![&'a']);
        // The order the boxes come in doesn't matter.
        assert_eq!(Roots::of([far, near]), roots);
    }

    #[test]
    fn crossing_children_go_in_the_walkers_order() {
        let mut o = Octree::default();
        // Eight lights, one in each level-11 cell of the level-12 cell at
        // the origin, inserted in slot order.
        for slot in 0..8 {
            let c = Vec3::new((slot >> 2 & 1) as f32, (slot >> 1 & 1) as f32, (slot & 1) as f32) * 2048.0 + Vec3::splat(1024.0);
            let (lo, hi) = cube(c, 10.0);
            o.insert(lo, hi, slot);
        }
        let (lo, hi) = cube(Vec3::splat(2048.0), 1000.0);
        assert_eq!(o.near(lo, hi), WALK.iter().collect::<Vec<_>>());
    }
}
