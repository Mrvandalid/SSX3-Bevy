//! The lit world instances' light sets (`docs/code/effects.md`, the
//! real-time lights; `docs/code/render.md`, *Light sets*): the renderer asks
//! `rtl_instance_lights` (`0x2F5128`) for the set of each instance it draws
//! with instance flag 0x4000. The set is kept in one of 32 records and only
//! rebuilt when the instance is new to them, or, for an instance whose entry
//! has flag 0x1000, when it has moved more than 10 cm since: its base set
//! (the WorldPainter Lighting setting's, at the instance) with the four
//! strongest lights near it added ([`add_lights`], `0x2F5818`). The kind-3
//! VU1 program evaluates the set as it is (routine 279): the lights are in
//! its ten coefficients, as a rider's are.

use glam::Vec3;
use ssx3_formats::irradiance::LightSet;
use ssx3_formats::world::light::{Light, kind};

use crate::light::{add_world_light, clear, pick};

/// How many records `rtl` keeps (0x180 bytes each at `+0x210`, the count at
/// `+0x3290`; hashed by the instance's id `+0x78` in 32 lists at `+0x3210`).
pub const RECORDS: usize = 32;

/// How many lights an instance takes (`rtl_instance_lights`'s 4 to
/// `0x2F5818`).
pub const LIGHTS: usize = 4;

/// An instance that follows its moves is lit again past this (cm).
const MOVED: f32 = 10.0;

/// Past this (cm) its base set is fetched again.
const REFETCH: f32 = 500.0;

/// Half the side of the box a record gathers its lights in (cm; 1000.0,
/// `0x447A0000`).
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
    /// Its box (`+0xC0` → an overlap box's `+0x10`, `+0x20`) and the
    /// lights in it (the box's near set, `+0x30`), by index.
    near: Option<([Vec3; 2], Vec<usize>)>,
    /// The base set (`+0xD0`).
    base: LightSet,
    /// The set drawn with (`+0x10`): the base and its lights.
    set: LightSet,
}

/// `rtl`'s instance records (the list `rtl_new` builds, tag
/// `RTLOverlapList`), by instance id `K`.
#[derive(Clone, Debug)]
pub struct InstanceLights<K> {
    records: Vec<Record<K>>,
}

impl<K> Default for InstanceLights<K> {
    fn default() -> Self {
        InstanceLights { records: Vec::with_capacity(RECORDS) }
    }
}

impl<K: Copy + PartialEq> InstanceLights<K> {
    /// `rtl_instance_lights` (`0x2F5128`) for instance `id` drawn on frame
    /// `frame`, now at `at` (cm): its record's set, and whether it was built
    /// again. A new record (the first 32 in turn, then the least recently
    /// asked for, `0x2F56F8`) is built at once; a kept one only when
    /// `follows` (the entry's flag 0x1000, instance `+0x08` bit 12, the third
    /// argument `0x2F4E70` passes) and the instance has moved more than 10 cm
    /// since it was built, its base set fetched again past 500 cm. Building
    /// gathers the lights whose box (`bounds`) meets a 2000 cm box around
    /// the instance unless it is still strictly inside the record's, takes
    /// `base` at it when fetching, and adds the four strongest of the
    /// gathered lights there ([`add_lights`]).
    pub fn light(&mut self, id: K, frame: u32, at: Vec3, follows: bool, lights: &[Light], base: impl FnOnce(Vec3) -> LightSet) -> (&LightSet, bool) {
        let found = self.records.iter().position(|r| r.id == id);
        let k = match found {
            Some(k) => k,
            None => {
                let fresh = Record { id, used: frame, at, near: None, base: clear(), set: clear() };
                if self.records.len() < RECORDS {
                    self.records.push(fresh);
                    self.records.len() - 1
                } else {
                    let k = self.least_used(frame);
                    self.records[k] = fresh;
                    k
                }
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
        let inside = r.near.as_ref().is_some_and(|([lo, hi], _)| (0..3).all(|c| lo[c] < at[c] && at[c] < hi[c]));
        if !inside {
            let (lo, hi) = (at - Vec3::splat(REACH), at + Vec3::splat(REACH));
            r.near = Some(([lo, hi], gather(lights, lo, hi)));
        }
        if refetch {
            r.base = base(at);
        }
        r.set = r.base;
        let near = r.near.as_ref().map_or(&[][..], |(_, n)| n.as_slice());
        add_lights(&mut r.set, at, near.iter().filter_map(|&i| lights.get(i)), LIGHTS);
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

/// The world's lights in the box `lo`–`hi` (the octree walk `0x330F18` into
/// an overlap box's near set): those whose own box meets it. The
/// directional lights, which would take a slot each and add nothing, and the
/// ambient ones are left out.
fn gather(lights: &[Light], lo: Vec3, hi: Vec3) -> Vec<usize> {
    lights
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == kind::SPOT || l.kind == kind::POINT)
        .filter(|(_, l)| (0..3).all(|c| l.bounds[0][c] <= hi[c] && lo[c] <= l.bounds[1][c]))
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(at: [f32; 3], range: f32) -> Light {
        let bounds = [[at[0] - range, at[1] - range, at[2] - range], [at[0] + range, at[1] + range, at[2] + range]];
        Light { kind: kind::POINT, intensity: 100.0, priority: 0.5, range, colour: [1.0, 0.5, 0.25], direction: [1.0, 0.0, 0.0], position: at, bounds, inner: 0.0, outer: 0.0, falloff: 2, cone_power: 0 }
    }

    fn base(_: Vec3) -> LightSet {
        let mut s = clear();
        s.0[0] = [0.5; 4];
        s
    }

    #[test]
    fn the_four_strongest_lights_are_added_to_the_base() {
        let lights: Vec<Light> = (1..=6).map(|k| point([200.0 * k as f32, 0.0, 0.0], 3000.0)).collect();
        let mut rtl = InstanceLights::default();
        let (set, built) = rtl.light((0u8, 1u32), 1, Vec3::ZERO, false, &lights, base);
        assert!(built);
        let mut want = base(Vec3::ZERO);
        add_lights(&mut want, Vec3::ZERO, &lights[..4], 8);
        assert_eq!(*set, want);
    }

    #[test]
    fn only_a_following_instance_is_lit_again_once_moved() {
        let lights = vec![point([0.0, 0.0, 300.0], 3000.0)];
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
        let lights = vec![point([0.0, 0.0, 300.0], 3000.0)];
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
}
