//! The lit world instances' light sets (`docs/code/effects.md`, the
//! real-time lights; `docs/code/render.md`, *Light sets*): the renderer asks
//! `rtl_instance_lights` (`0x2F5128`) for the set of each instance it draws
//! with instance flag 0x4000. The set is kept in one of 32 records and only
//! rebuilt when the instance is new to them, or, for an instance whose entry
//! has flag 0x1000, when it has moved more than 10 cm since: its base set
//! (the WorldPainter Lighting setting's, at the instance) with the four
//! strongest lights near it added ([`add_lights`], `0x2F5818`), near meaning
//! on the octree's near set for a 2000 cm box about it, cached in one of
//! eight overlap boxes the records share. The kind-3 VU1 program evaluates
//! the set as it is (routine 279): the lights are in its ten coefficients,
//! as a rider's are.

use glam::Vec3;
use ssx3_formats::irradiance::LightSet;
use ssx3_formats::world::light::Light;

use crate::light::{WorldLights, add_world_light, clear, pick};

/// How many records `rtl` keeps (0x180 bytes each at `+0x210`, the count at
/// `+0x3290`; hashed by the instance's id `+0x78` in 32 lists at `+0x3210`).
pub const RECORDS: usize = 32;

/// How many overlap boxes the records share (0x40 bytes each at
/// `rtl+0x10`).
pub const BOXES: usize = 8;

/// How many lights an instance takes (`rtl_instance_lights`'s 4 to
/// `0x2F5818`).
pub const LIGHTS: usize = 4;

/// An instance that follows its moves is lit again past this (cm).
const MOVED: f32 = 10.0;

/// Past this (cm) its base set is fetched again.
const REFETCH: f32 = 500.0;

/// Half the side of an overlap box (cm; 1000.0, `0x447A0000`).
const REACH: f32 = 1000.0;

/// `0x2F5818`: the `n` lights reaching `p` most strongly ([`pick`],
/// `rtl_pick_lights` `0x2F5890`) each added to `set` at `p`
/// ([`add_world_light`], `lightset_add_world_light` `0x38A1F8`).
pub fn add_lights<'a>(set: &mut LightSet, p: Vec3, lights: impl IntoIterator<Item = &'a Light>, n: usize) {
    for light in pick(lights, p, n) {
        add_world_light(set, p, light);
    }
}

/// One instance's record.
#[derive(Clone, Debug)]
struct Record<K> {
    /// The instance (`+0x00`).
    id: K,
    /// The frame it was last asked for (`+0x04`).
    used: u32,
    /// Where it was lit (`+0xB0`).
    at: Vec3,
    /// Its overlap box (`+0xC0`), its own while the box's owner is this
    /// record's instance. A record taken over keeps the last one's.
    boxed: Option<usize>,
    /// The base set (`+0xD0`).
    base: LightSet,
    /// The set drawn with (`+0x10`): the base and its lights.
    set: LightSet,
}

/// An overlap box (`rtl+0x10` + 0x40 × k).
#[derive(Clone, Debug)]
struct Overlap<K> {
    /// The instance it was taken for (`+0x00`, −1 free).
    owner: Option<K>,
    /// The frame its record was last built (`+0x04`).
    used: u32,
    /// The box (`+0x10`, `+0x20`).
    lo: Vec3,
    hi: Vec3,
    /// Its near set's lights (`+0x30`), by index into
    /// [`WorldLights::lights`].
    near: Vec<usize>,
}

/// `rtl`'s instance records (the list `rtl_new` builds, tag
/// `RTLOverlapList`), by instance id `K`, and their overlap boxes.
#[derive(Clone, Debug)]
pub struct InstanceLights<K> {
    records: Vec<Record<K>>,
    boxes: Vec<Overlap<K>>,
}

impl<K> Default for InstanceLights<K> {
    fn default() -> Self {
        let free = || Overlap { owner: None, used: 0, lo: Vec3::ZERO, hi: Vec3::ZERO, near: Vec::new() };
        InstanceLights { records: Vec::with_capacity(RECORDS), boxes: (0..BOXES).map(|_| free()).collect() }
    }
}

impl<K: Copy + PartialEq> InstanceLights<K> {
    /// `rtl_boxes_clear` (`0x2F56C0`, on a location's unloading): every
    /// overlap box's owner none, so each record takes and fills one again
    /// when it is next built.
    pub fn boxes_clear(&mut self) {
        for b in &mut self.boxes {
            b.owner = None;
        }
    }

    /// `rtl_instance_lights` (`0x2F5128`) for instance `id` drawn on frame
    /// `frame`, now at `at` (cm): its record's set, and whether it was built
    /// again. A new record (the first 32 in turn, then the least recently
    /// asked for, `0x2F56F8`) is built at once; a kept one only when
    /// `follows` (the entry's flag 0x1000, instance `+0x08` bit 12, the third
    /// argument `0x2F4E70` passes) and the instance has moved more than 10 cm
    /// since it was built, its base set fetched again past 500 cm. Building
    /// takes an overlap box when the record's is no longer the instance's
    /// ([`take_box`]), makes the box 2000 cm about the place and fills its
    /// near set (the octree walk `0x330F18`, [`WorldLights::near`]) when it
    /// is newly taken or the place is not strictly inside it, takes `base` at
    /// the place when fetching, and adds the four strongest of the box's
    /// lights there ([`add_lights`]).
    pub fn light(&mut self, id: K, frame: u32, at: Vec3, follows: bool, world: &WorldLights, base: impl FnOnce(Vec3) -> LightSet) -> (&LightSet, bool) {
        let found = self.records.iter().position(|r| r.id == id);
        let k = match found {
            Some(k) => k,
            None if self.records.len() < RECORDS => {
                self.records.push(Record { id, used: frame, at, boxed: None, base: clear(), set: clear() });
                self.records.len() - 1
            }
            None => {
                let k = self.least_used(frame);
                self.records[k].id = id;
                k
            }
        };
        let r = &mut self.records[k];
        r.used = frame;
        let (moved, refetch) = match found {
            None => (true, true),
            Some(_) if follows => {
                let d = (at - r.at).length();
                (MOVED < d, REFETCH < d)
            }
            Some(_) => (false, false),
        };
        if !moved {
            return (&r.set, false);
        }
        r.at = at;
        let own = r.boxed.filter(|&b| self.boxes[b].owner == Some(id));
        let (b, fresh) = match own {
            Some(b) => (b, false),
            None => {
                let b = take_box(&self.boxes, frame);
                self.boxes[b].owner = Some(id);
                r.boxed = Some(b);
                (b, true)
            }
        };
        let overlap = &mut self.boxes[b];
        overlap.used = frame;
        let inside = (0..3).all(|c| overlap.lo[c] < at[c] && at[c] < overlap.hi[c]);
        if fresh || !inside {
            overlap.lo = at - Vec3::splat(REACH);
            overlap.hi = at + Vec3::splat(REACH);
            overlap.near = world.near(overlap.lo, overlap.hi);
        }
        if refetch {
            r.base = base(at);
        }
        r.set = r.base;
        add_lights(&mut r.set, at, overlap.near.iter().filter_map(|&i| world.lights.get(i)), LIGHTS);
        (&r.set, true)
    }

    /// `0x2F56F8`: the record asked for least recently (the first of them),
    /// taken off its list.
    fn least_used(&self, frame: u32) -> usize {
        let mut best = (0, frame.wrapping_add(1));
        for (k, r) in self.records.iter().enumerate() {
            if r.used < best.1 {
                best = (k, r.used);
            }
        }
        best.0
    }
}

/// `rtl_box_take` (`0x2F5798`): the boxes looked at in turn, the first free
/// one taken at once; with none free, the one built longest before `frame`
/// (the first of them).
fn take_box<K>(boxes: &[Overlap<K>], frame: u32) -> usize {
    let mut best = (0, frame.wrapping_add(1));
    for (k, b) in boxes.iter().enumerate() {
        if b.owner.is_none() {
            return k;
        }
        if b.used < best.1 {
            best = (k, b.used);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::light::kind;

    fn point(at: [f32; 3], range: f32) -> Light {
        let bounds = [[at[0] - range, at[1] - range, at[2] - range], [at[0] + range, at[1] + range, at[2] + range]];
        Light { flags: 0, kind: kind::POINT, intensity: 100.0, priority: 0.5, range, colour: [1.0, 0.5, 0.25], direction: [1.0, 0.0, 0.0], position: at, bounds, inner: 0.0, outer: 0.0, falloff: 2, cone_power: 0 }
    }

    fn base(_: Vec3) -> LightSet {
        let mut s = clear();
        s.0[0] = [0.5; 4];
        s
    }

    #[test]
    fn the_four_strongest_lights_are_added_to_the_base() {
        let lights = WorldLights::new((1..=6).map(|k| point([200.0 * k as f32, 0.0, 0.0], 3000.0)));
        let mut rtl = InstanceLights::default();
        let (set, built) = rtl.light((0u8, 1u32), 1, Vec3::ZERO, false, &lights, base);
        assert!(built);
        let mut want = base(Vec3::ZERO);
        add_lights(&mut want, Vec3::ZERO, &lights.lights[..4], 8);
        assert_eq!(*set, want);
    }

    #[test]
    fn only_placed_lights_are_picked() {
        // A refused light (flag 0x100) and a directional one, though both
        // reach, are never on a near set.
        let mut refused = point([0.0, 0.0, 300.0], 3000.0);
        refused.flags = 0x100;
        let mut sun = point([0.0, 0.0, 300.0], 3000.0);
        sun.kind = kind::DIRECTIONAL;
        let lights = WorldLights::new([refused, sun]);
        assert!(lights.near(Vec3::splat(-1000.0), Vec3::splat(1000.0)).is_empty());
        let mut rtl = InstanceLights::default();
        assert_eq!(*rtl.light(1u32, 1, Vec3::ZERO, false, &lights, base).0, base(Vec3::ZERO));
    }

    #[test]
    fn only_a_following_instance_is_lit_again_once_moved() {
        let lights = WorldLights::new([point([0.0, 0.0, 300.0], 3000.0)]);
        let mut rtl = InstanceLights::default();
        rtl.light(1u32, 1, Vec3::ZERO, false, &lights, base);
        let far = Vec3::new(2000.0, 0.0, 0.0);
        // Not following: kept where it was first lit.
        let (kept, built) = rtl.light(1u32, 2, far, false, &lights, base);
        assert!(!built);
        let first = *kept;
        // Following: 10 cm is not enough, 11 is.
        rtl.light(2u32, 1, Vec3::ZERO, true, &lights, base);
        assert!(!rtl.light(2u32, 2, Vec3::new(10.0, 0.0, 0.0), true, &lights, base).1);
        let (set, built) = rtl.light(2u32, 3, Vec3::new(11.0, 0.0, 0.0), true, &lights, base);
        assert!(built && *set != first);
    }

    #[test]
    fn the_least_recently_drawn_record_is_replaced() {
        let lights = WorldLights::new([point([0.0, 0.0, 300.0], 3000.0)]);
        let mut rtl = InstanceLights::default();
        for id in 0..RECORDS as u32 {
            rtl.light(id, id, Vec3::ZERO, false, &lights, base);
        }
        // Instance 0 drawn again: kept; a 33rd takes instance 1's record.
        assert!(!rtl.light(0, 40, Vec3::ZERO, false, &lights, base).1);
        assert!(rtl.light(100, 41, Vec3::ZERO, false, &lights, base).1);
        assert!(!rtl.light(0, 42, Vec3::ZERO, false, &lights, base).1);
        assert!(rtl.light(1, 43, Vec3::ZERO, false, &lights, base).1);
    }

    #[test]
    fn a_kept_box_keeps_its_lights_until_the_place_leaves_it() {
        // A light in the level-11 cell next door: its grown cell reaches
        // x = 1638.4, so a box about x = 700 meets it and one about x = 600
        // doesn't.
        let lights = WorldLights::new([point([3000.0, 1000.0, 1000.0], 100.0)]);
        let mut rtl = InstanceLights::default();
        let at = |x: f32| Vec3::new(x, 1000.0, 1000.0);
        rtl.light(1u32, 1, at(700.0), true, &lights, base);
        assert_eq!(rtl.boxes[0].near, vec![0]);
        // Moved to 600: still inside its box (−300 to 1700), the near set kept.
        rtl.light(1u32, 2, at(600.0), true, &lights, base);
        assert_eq!((rtl.boxes[0].lo.x, rtl.boxes[0].near.len()), (-300.0, 1));
        // Out of it at −400: a new box, without the light.
        rtl.light(1u32, 3, at(-400.0), true, &lights, base);
        assert!(rtl.boxes[0].near.is_empty());
    }

    #[test]
    fn eight_boxes_go_round_the_records() {
        let lights = WorldLights::new([point([0.0, 0.0, 300.0], 3000.0)]);
        let mut rtl = InstanceLights::default();
        for id in 0..9u32 {
            rtl.light(id, id + 1, Vec3::ZERO, false, &lights, base);
        }
        // The ninth took the box built longest ago, instance 0's.
        assert_eq!(rtl.boxes[0].owner, Some(8));
        assert_eq!(rtl.records[8].boxed, Some(0));
        // Instance 0, moving, has lost its box: it takes the next oldest.
        rtl.light(0u32, 20, Vec3::new(50.0, 0.0, 0.0), true, &lights, base);
        assert_eq!((rtl.records[0].boxed, rtl.boxes[1].owner), (Some(1), Some(0)));
    }
}
