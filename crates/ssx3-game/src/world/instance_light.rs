//! The lit world instances' light sets (`ssx3_fx::instance_light`;
//! `docs/code/effects.md`, the real-time lights): each frame, every lit
//! instance drawn (instance flag 0x4000) asks `rtl_instance_lights`
//! (`0x2F5128`) for its set, which is built again when the instance is new to
//! the 32 records or, following its moves (entry flag 0x1000), has moved more
//! than 10 cm: its base set (`crate::world::lit_set`, from the player's
//! location's WorldPainter) with the four strongest lights of the octree's
//! near set about it. Its materials, its own, take the set (`ModelMaterial`,
//! the kind-3 program's light routine 279). A MultiSplineModifier's copies
//! are drawn through the instance itself (`0x35AEE0` → `0x3560D0` →
//! `gfx_draw_model`), so they ask for the same record, from the instance's
//! own place, and show its set.
//!
//! **The order they ask in** is the draw's (`gfx_draw_model` `0x37DD78`
//! asks as each is drawn), view by view: first the instances whose drawing
//! is their Object's (`world_draw_object_groups` `0x230630`, before the
//! lists: the wrappers in group 1's list, newest first, each drawing its
//! modifiers' first, `wrapper_draw_instance` `0x355D60`, so a
//! MultiSplineModifier's copies, then the instance), each passing when one
//! of its boxes does the view's box test (a moved one's moving bounds and
//! its copies' boxes; a still one's own box, with its sphere through the
//! occluders, `occluders_hide_sphere`); then the view's instance lists as
//! the draw test files them ([`ssx3_fx::patch_lists::draw_list`] over the
//! other lit instances' octree, newest loaded first in a node), the
//! unclipped then the clipped; the first view's then the second's. Any
//! still left (drawn by the port but by neither test) after, in load
//! order.

use bevy::prelude::*;
use ssx3_formats::irradiance::LightSet;
use ssx3_fx::instance_light::InstanceLights;

use crate::render::gs::ModelMaterial;

/// Where an instance is lit from (`rtl_instance_lights`): its own place
/// (`+0x40`), or, once it has a world object (`+0x0C`), its model object 0's
/// (`instance_object_matrix` `0x34F9A0`).
pub enum Object0 {
    /// Object 0's origin in the instance's space (a model drawn whole).
    Placed(Vec3),
    /// Object 0's entity (a model whose objects move on their own).
    Entity(Entity),
}

/// A lit instance (on its root entity), drawn with materials of its own.
#[derive(Component)]
pub struct LitInstance {
    /// Its location and instance id (`+0x78`).
    id: (u8, u32),
    /// Its entry's flag 0x1000: lit again when it has moved
    /// (`rtl_instance_lights`'s third argument, `0x2F4E70`).
    follows: bool,
    object0: Object0,
    /// Its meshes (found the first time it is looked at).
    meshes: Vec<Entity>,
    /// Its copies' meshes, once spawned, and the materials of their own
    /// they were given (by the shared one each replaced).
    copies: Vec<Entity>,
    copy_materials: Vec<(AssetId<ModelMaterial>, Handle<ModelMaterial>)>,
    /// The set its materials hold.
    shown: Option<LightSet>,
    listed: Listed,
}

/// Where a lit instance sits in the instances' draw list: its load order
/// (`chunkresolve_block_loaded` puts each at the head of its cell's list),
/// and its box (`+0x60`–`+0x74`) and sphere (`+0x50`) on the disc (game
/// space, cm), which nothing moves.
#[derive(Clone, Copy)]
pub struct Listed {
    pub order: u32,
    /// Its page (`+0x7E`), whose blocks' arrival puts it at the head of
    /// its cell's list.
    pub page: i16,
    pub bounds: ssx3_fx::patch_lists::Bounds,
}

impl LitInstance {
    pub fn new(id: (u8, u32), follows: bool, object0: Object0, listed: Listed) -> Self {
        LitInstance { id, follows, object0, meshes: Vec::new(), copies: Vec::new(), copy_materials: Vec::new(), shown: None, listed }
    }
}

/// A lit instance whose drawing is its Object's: its place in group 1's
/// list (the creation serial) and, with a motion modifier, its moving
/// bounds and its copies' boxes (`Runtime::moving_bounds`).
pub struct ObjectDrawn {
    pub serial: u64,
    pub moving: Option<Vec<(Vec3, Vec3)>>,
}

/// The order this frame's lit instances ask in (indices into `lit`, each
/// once): view by view, those their Objects draw, newest first, then the
/// draw lists, the unclipped then the clipped, over an octree of the other
/// lit instances by their disc boxes; then the rest in load order.
fn ask_order(lit: &[(Listed, Option<ObjectDrawn>)], views: &crate::render::in_view::ViewOccluders, roots: &ssx3_fx::octree::Roots, arrived: impl Fn(i16) -> u64) -> Vec<usize> {
    // Filed as their pages' blocks arrived, a page's in file order
    // (`crate::render::cull`'s lists).
    let mut by_load: Vec<usize> = (0..lit.len()).collect();
    by_load.sort_by_key(|&k| (arrived(lit[k].0.page), lit[k].0.order));
    let mut objects: Vec<usize> = (0..lit.len()).filter(|&k| lit[k].1.is_some()).collect();
    objects.sort_by_key(|&k| std::cmp::Reverse(lit[k].1.as_ref().map_or(0, |o| o.serial)));
    let mut tree = ssx3_fx::octree::Octree::<u32>::with_roots(roots);
    for &k in by_load.iter().filter(|&&k| lit[k].1.is_none()) {
        let b = lit[k].0.bounds;
        tree.insert(b.lo, b.hi, k as u32);
    }
    let mut asked = vec![false; lit.len()];
    let mut out = Vec::with_capacity(lit.len());
    let first = views.1.as_ref().map(|v| (&views.0, v));
    let second = views.2.as_ref().map(|(o, v)| (o, v));
    for (occluders, view) in first.into_iter().chain(second) {
        let shown = |lo: Vec3, hi: Vec3| ssx3_fx::view::box_test(view, lo, hi) != ssx3_fx::view::BoxTest::Outside;
        for &k in &objects {
            let (l, Some(o)) = &lit[k] else { continue };
            let passes = match &o.moving {
                Some(boxes) => boxes.iter().any(|&(lo, hi)| shown(lo, hi)),
                None => shown(l.bounds.lo, l.bounds.hi) && !occluders.hides_sphere(l.bounds.centre, l.bounds.radius),
            };
            if passes && !std::mem::replace(&mut asked[k], true) {
                out.push(k);
            }
        }
        let list = ssx3_fx::patch_lists::draw_list(&tree, |k| Some(lit[k as usize].0.bounds), view, occluders);
        for (k, _) in list.drawn() {
            if !std::mem::replace(&mut asked[k as usize], true) {
                out.push(k as usize);
            }
        }
    }
    out.extend(by_load.into_iter().filter(|&k| !asked[k]));
    out
}

/// `rtl`'s records and the frame count they're stamped with (the main
/// loop's `[gp+0x2AF4]+0x18`).
#[derive(Default)]
pub struct Records {
    rtl: InstanceLights<(u8, u32)>,
    frame: u32,
    /// The lights' removal count last seen (a location's unloading clears
    /// the overlap boxes, `rtl_boxes_clear`).
    removals: u64,
}

/// Bevy (metres, Y up) to game space (cm, Z up).
fn game(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y) * 100.0
}

/// Each lit instance drawn this frame (a mesh of it or of one of its copies
/// in view) asks for its set, in the draw's order ([`ask_order`]); a set
/// that changed goes to its materials and its copies'.
#[allow(clippy::too_many_arguments)]
pub fn light_instances(
    mut commands: Commands,
    lighting: Option<Res<crate::render::rider_light::Lighting>>,
    painters: Option<Res<crate::render::fog::Painters>>,
    scripts: Option<Res<crate::world::WorldScripts>>,
    ride: Option<Res<crate::ride::Ride>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut records: Local<crate::mode::Fresh<Records>>,
    mut instances: Query<(Entity, &mut LitInstance, &GlobalTransform)>,
    copies: Query<(&crate::world::ScriptCopy, &Children)>,
    children: Query<&Children>,
    seen: Query<&ViewVisibility>,
    globals: Query<&GlobalTransform>,
    meshes: Query<&MeshMaterial3d<ModelMaterial>>,
    mut materials: ResMut<Assets<ModelMaterial>>,
    mut dynamic: ResMut<crate::render::dynamic::Dynamic<ModelMaterial>>,
    (views, roots, stream): (Res<crate::render::in_view::ViewOccluders>, Option<Res<crate::world::WorldRoots>>, Option<Res<crate::world::stream::WorldStream>>),
) {
    let records = records.get(&race_epoch);
    let Some(lighting) = lighting else { return };
    let Records { rtl, frame, removals } = &mut *records;
    if *removals != lighting.removals {
        *removals = lighting.removals;
        rtl.boxes_clear();
    }
    *frame = frame.wrapping_add(1);
    // The WorldPainter the query reads is the player's location's (gp+0x788,
    // set by the riders' effects step from the player's ground); with no
    // race, the instance's own.
    let player = ride.as_ref().map(|r| r.race.painter.location);
    let mut drawn = Vec::new();
    for (e, mut inst, _) in &mut instances {
        if inst.meshes.is_empty() {
            inst.meshes = children.iter_descendants(e).filter(|&d| meshes.contains(d)).collect();
        }
        if inst.copies.is_empty() {
            inst.copies = copies.iter().filter(|(c, _)| (c.location, c.id) == inst.id).flat_map(|(_, cs)| cs.iter()).filter(|&d| meshes.contains(d)).collect();
        }
        let in_view = |d: &Entity| seen.get(*d).is_ok_and(|v| v.get());
        if inst.meshes.iter().chain(&inst.copies).any(in_view) {
            drawn.push((e, inst.listed, inst.id));
        }
    }
    // Those whose drawing is their object's (`Runtime::drawn_by_object`).
    let lit: Vec<(Listed, Option<ObjectDrawn>)> = drawn
        .iter()
        .map(|&(_, listed, (location, id))| {
            let rt = scripts.as_ref().and_then(|s| s.scripts.runtimes.get(&location));
            let object = rt.filter(|rt| rt.drawn_by_object(id)).and_then(|rt| Some(ObjectDrawn { serial: rt.serial_of(id)?, moving: rt.moving_bounds(id) }));
            (listed, object)
        })
        .collect();
    let arrived = |page: i16| stream.as_ref().map_or(0, |s| s.streaming.cache.arrived(page));
    for k in ask_order(&lit, &views, &roots.map(|r| r.0).unwrap_or_default(), arrived) {
        let Ok((_, mut inst, root)) = instances.get_mut(drawn[k].0) else { continue };
        let (location, id) = inst.id;
        let has_object = scripts.as_ref().and_then(|s| s.scripts.runtimes.get(&location)).is_some_and(|rt| rt.objects.contains_key(&id));
        let at = match (&inst.object0, has_object) {
            (_, false) => root.translation(),
            (Object0::Placed(p), true) => root.transform_point(*p),
            (Object0::Entity(o), true) => globals.get(*o).map_or(root.translation(), GlobalTransform::translation),
        };
        let base = |p: Vec3| {
            let painter = painters.as_ref().and_then(|ps| ps.0.get(&player.unwrap_or(location)));
            let k = crate::world::lit_set(painter, &lighting.irr, p.x, p.y, lighting.default);
            lighting.irr.get(k).copied().unwrap_or_else(ssx3_fx::light::clear)
        };
        let (set, built) = rtl.light(inst.id, *frame, game(at), inst.follows, &lighting.lights, base);
        let set = *set;
        // The copies drawn with a material shared with other instances get
        // one of their own, holding the set.
        let LitInstance { copies: copy_meshes, copy_materials, .. } = &mut *inst;
        for &d in copy_meshes.iter() {
            let Ok(m) = meshes.get(d) else { continue };
            if copy_materials.iter().any(|(_, own)| own.id() == m.0.id()) {
                continue;
            }
            let own = match copy_materials.iter().find(|(shared, _)| *shared == m.0.id()) {
                Some((_, own)) => own.clone(),
                None => {
                    let Some(mut copy) = materials.get(&m.0).cloned() else { continue };
                    copy.set_light(&set);
                    let own = materials.add(copy);
                    copy_materials.push((m.0.id(), own.clone()));
                    own
                }
            };
            commands.entity(d).insert(MeshMaterial3d(own));
        }
        if !built || inst.shown.as_ref() == Some(&set) {
            continue;
        }
        inst.shown = Some(set);
        // In the materials' slots (`crate::render::dynamic`).
        for &d in &inst.meshes {
            if let Ok(m) = meshes.get(d) {
                dynamic.edit(&mut materials, &m.0, |m| m.set_light(&set));
            }
        }
        for (_, own) in &inst.copy_materials {
            dynamic.edit(&mut materials, own, |m| m.set_light(&set));
        }
    }
}
