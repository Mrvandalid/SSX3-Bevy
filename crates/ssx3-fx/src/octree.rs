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
//! `ssx3-audio`'s sound triggers keep their own copy of the key
//! (`wtrig.rs`).

use glam::Vec3;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Debug)]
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
#[derive(Clone, Copy, Debug)]
struct Root {
    key: Key,
    node: usize,
}

/// The order the walkers visit a crossing node's children (`0x339060`,
/// `0x33B210`): by the slot's bits, z changing first, then y, then x, each
/// step one bit.
const WALK: [usize; 8] = [0, 1, 3, 2, 6, 7, 5, 4];

/// The octree's roots and nodes, holding the objects of its third list.
#[derive(Clone, Debug)]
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
        self.nodes[at].others.push(item);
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
