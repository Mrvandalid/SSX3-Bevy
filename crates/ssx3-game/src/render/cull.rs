//! The world's instances drawn by the draw's lists, as the game picks them
//! (`world_draw_view_cull` `0x22ADC8`, `docs/code/render.md`, *What is
//! drawn*): each frame the view drawn is walked down the world's octree
//! (`world_octree_cull` `0x22A820`, [`ssx3_fx::octree`]) and every instance
//! on a node it keeps goes through the instance draw test (`0x229FB8`: its
//! flags, its location active and its leaf page in) and, on a node crossing
//! the view, its box through the view's clip matrix and its sphere through
//! the occluders still on ([`ssx3_fx::patch_lists::draw_list`], the same
//! filing as the terrain's patches). An instance on neither list isn't
//! drawn. In split screen each view draws what its own lists hold: both
//! views' cameras share the world's entities, shown when either view's
//! lists hold them, and each camera leaves out what its view's don't
//! (`crate::render::in_view::SplitDraw`), so the instances keep Bevy's culling
//! (per camera) while there are two views.
//!
//! The lists are the authority: a listed instance's entities are left out
//! of Bevy's own culling (`NoCpuCulling`: no frustum, range or per-camera
//! visibility pass over them each frame), and only the instances whose
//! answer changed since the last frame have their visibility set, so
//! nothing below them is visited otherwise. Bevy's GPU culling (when the
//! device has it) still skips a mesh wholly outside a view, which leaves the
//! picture as it is.
//!
//! An instance whose drawing is its object's (`Runtime::drawn_by_object`)
//! is off the lists, tested as its object's draw tests it
//! (`wrapper_draw_instance` `0x355D60`: still, its box from the disc
//! through the view's box test and its sphere through the occluders alone;
//! moved by a motion modifier, its object's moving bounds through the box
//! test and no occluder), and sent first, in object group 1's order
//! (newest first: `world_draw_object_groups` `0x230630`, `objects_draw`
//! `0x354B68`), however its object moves it or poses its pieces.
//!
//! An instance whose place or pieces move otherwise (a MeshAnim's pieces,
//! which `meshanim_draw` `0x3522D8` draws with no test, sent in its place
//! in group 1) leaves the lists the first frame it moves, and is then shown
//! by `crate::world`'s `hide_scripted` (Bevy's frustum dropping only what
//! the GS would clip away whole); a plant swaying (`Sways`) stays listed,
//! its box from the disc as the game's.
//!
//! `SSX3_CULL` logs the count drawn each second (the instances with a
//! piece Bevy's visibility leaves on, so the same count whichever culls),
//! and with `SSX3_CULL_DUMP=<file>` writes their keys (location, id) there.
//!
//! The lists drop what Bevy's frustum kept: an instance wholly past the far
//! plane (Bevy's frustum has none, its range test reaches past it), which
//! the shaders' clip already left undrawn. The flag-8 models' pieces
//! (`crate::render::gs_layer7`) keep Bevy's culling (see [`cull_instances`]).

use bevy::camera::visibility::{NoCpuCulling, RenderLayers, VisibilitySystems};
use bevy::prelude::*;
use ssx3_formats::world::model::Instance;
use ssx3_fx::octree::Octree;
use ssx3_fx::patch_lists::{Bounds, draw_list};

pub struct CullPlugin;

impl Plugin for CullPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (leave_lists, cull_instances)
                .chain()
                .after(crate::render::in_view::InViewSet)
                .before(VisibilitySystems::VisibilityPropagate)
                .in_set(crate::mode::RaceSystems),
        );
        if std::env::var_os("SSX3_CULL").is_some() {
            app.add_systems(Last, count_drawn);
        }
    }

    /// Bevy draws a mesh out of its own culling only with the GPU's
    /// preprocessing (else the mesh is never drawn): without it the
    /// listed instances keep Bevy's culling under the lists' answer.
    fn finish(&self, app: &mut App) {
        let gpu = app
            .get_sub_app(bevy::render::RenderApp)
            .and_then(|r| r.world().get_resource::<bevy::render::batching::gpu_preprocessing::GpuPreprocessingSupport>())
            .is_some_and(|s| s.is_available());
        app.insert_resource(OwnCulling(gpu));
    }
}

/// Whether the listed instances are left out of Bevy's culling.
#[derive(Resource)]
struct OwnCulling(bool);

/// How an object's draw tests its instance (`wrapper_draw_instance`
/// `0x355D60`; a MeshAnim's, `meshanim_draw` `0x3522D8`, tests nothing).
#[derive(Clone, Copy, PartialEq)]
enum ObjectTest {
    /// Still: its box from the disc through the view's box test, its
    /// sphere through the occluders.
    Still,
    /// Moved: its object's moving bounds through the view's box test.
    Moving(Vec3, Vec3),
    None,
}

/// An instance root drawn by the lists: its place in the world's list.
#[derive(Component, Clone, Copy)]
pub struct Listed(u32);

/// A piece of a listed instance.
#[derive(Component)]
pub struct ListedPiece;

/// The world's octree with its instances, and what the draw test reads of
/// each (by its place in the world's list).
#[derive(Resource)]
pub struct InstanceCull {
    tree: Octree<u32>,
    instances: Vec<Entry>,
    /// Each instance on the lists last frame.
    shown: Vec<bool>,
    /// This frame's, being filed.
    next: Vec<bool>,
    /// Out of Bevy's culling: the views that drew them then (`None`
    /// before they are, or while they are put back for a frame).
    adopted: Option<Vec<Entity>>,
    /// Each instance's place in the world's list, by its key.
    index: std::collections::HashMap<(u8, u32), u32>,
    /// The streaming's change count the lists were last ordered at.
    ordered: Option<u64>,
}

#[derive(Clone)]
struct Entry {
    /// The root, while the lists draw it.
    root: Option<Entity>,
    key: (u8, u32),
    stream: (u8, i16),
    bounds: Bounds,
}

/// The instances as they are spawned (`crate::world`'s `spawn_models`).
pub struct Builder(Vec<Entry>);

impl Builder {
    pub fn new(count: usize) -> Builder {
        let none = Entry { root: None, key: (0, 0), stream: (0xFF, 0), bounds: Bounds { lo: Vec3::ZERO, hi: Vec3::ZERO, centre: Vec3::ZERO, radius: 0.0 } };
        Builder(vec![none; count])
    }

    /// Instance `order` of the world's list, spawned as `root`: drawn by the
    /// lists from now (hidden until they hold it). Its box (`+0x60`) and
    /// sphere (`+0x50`) as on the disc.
    pub fn add(&mut self, root: &mut EntityCommands, order: usize, inst: &Instance) {
        root.insert((Listed(order as u32), Visibility::Hidden));
        self.0[order] = Entry {
            root: Some(root.id()),
            key: inst.id,
            stream: inst.stream,
            bounds: Bounds { lo: Vec3::from(inst.bounds.0), hi: Vec3::from(inst.bounds.1), centre: Vec3::new(inst.sphere[0], inst.sphere[1], inst.sphere[2]), radius: inst.sphere[3] },
        };
    }

    /// What a listed instance's piece takes.
    pub fn piece(&self) -> impl Fn(&mut EntityCommands) {
        |piece| {
            piece.insert(ListedPiece);
        }
    }

    /// The resource, over the world's octree (its lists holding the
    /// instances by their place in the world's list).
    pub fn finish(self, tree: Octree<u32>) -> InstanceCull {
        let n = self.0.len();
        let index = self.0.iter().enumerate().filter(|(_, e)| e.root.is_some()).map(|(k, e)| (e.key, k as u32)).collect();
        InstanceCull { tree, instances: self.0, shown: vec![false; n], next: vec![false; n], adopted: None, index, ordered: None }
    }
}

/// An instance whose place or pieces its scripts move leaves the lists
/// (shown, for `hide_scripted` and the occluders to take it from the next
/// frame), unless its object draws it (`Runtime::draws_by_object`: tested
/// as `wrapper_draw_instance` tests it, [`cull_instances`]): a MeshAnim's
/// pieces, which `meshanim_draw` (`0x3522D8`) draws with no test; a
/// swaying plant's place moves with the sway and stays.
#[allow(clippy::type_complexity)]
fn leave_lists(
    mut commands: Commands,
    cull: Option<ResMut<InstanceCull>>,
    scripts: Option<Res<crate::world::WorldScripts>>,
    roots: Query<(Entity, &Listed, Ref<Transform>), (Changed<Transform>, Without<crate::world::Sways>)>,
    pieces: Query<(&ChildOf, Ref<Transform>), (With<ListedPiece>, Changed<Transform>)>,
    listed: Query<(&Listed, &Children)>,
) {
    let Some(mut cull) = cull else { return };
    let moved = roots.iter().filter(|(_, _, t)| !t.is_added()).map(|(e, ..)| e).chain(pieces.iter().filter(|(_, t)| !t.is_added()).map(|(c, _)| c.parent()));
    let moved: Vec<Entity> = moved.collect();
    for root in moved {
        let Ok((&Listed(k), children)) = listed.get(root) else { continue };
        let (l, id) = cull.instances[k as usize].key;
        if scripts.as_ref().and_then(|s| s.scripts.runtimes.get(&l)).is_some_and(|rt| rt.draws_by_object(id)) {
            continue;
        }
        cull.instances[k as usize].root = None;
        cull.shown[k as usize] = false;
        commands.entity(root).remove::<(Listed, NoCpuCulling)>().insert(Visibility::Inherited);
        for &c in children {
            commands.entity(c).remove::<(ListedPiece, NoCpuCulling)>();
        }
    }
}

/// The frame's lists for each view drawn (`crate::render::in_view::ViewOccluders`:
/// the views and their occluders), and the instances whose answer changed
/// shown or hidden.
#[allow(clippy::too_many_arguments)]
fn cull_instances(
    mut commands: Commands,
    cull: Option<ResMut<InstanceCull>>,
    own: Res<OwnCulling>,
    views: Res<crate::render::in_view::ViewOccluders>,
    scripts: Option<Res<crate::world::WorldScripts>>,
    stream: Option<Res<crate::world::stream::WorldStream>>,
    pieces: Query<&Children, With<Listed>>,
    mut roots: Query<&mut Visibility, With<Listed>>,
    cameras: Query<(Entity, &Camera, Option<&RenderLayers>), With<Camera3d>>,
    unseen: (Query<&MeshMaterial3d<crate::render::gs::ModelMaterial>>, Res<Assets<crate::render::gs::ModelMaterial>>),
    mut split: ResMut<crate::render::in_view::SplitDraw>,
    mut send: ResMut<crate::render::gs_sort::SendOrder>,
) {
    let Some(mut cull) = cull else { return };
    let cull = &mut *cull;
    // The lists in the order the blocks' arrivals left them: each instance
    // inserted at the head of its cell's list as its page's blocks come in
    // (`chunkresolve_block_loaded` `0x3AA9B8`, `octree_insert`), the last
    // page's first, a page's own in file order (its last first), as the
    // terrain's (`crate::render::tess`).
    if let Some(s) = stream.as_ref() {
        let cache = &s.streaming.cache;
        if cull.ordered != Some(cache.changes()) {
            cull.ordered = Some(cache.changes());
            let arrived: Vec<u64> = cull.instances.iter().map(|e| cache.arrived(e.stream.1)).collect();
            cull.tree.order_lists_by(|&k| (arrived[k as usize], k));
        }
    }
    // Two views: each camera's visible meshes are its own to trim, which
    // Bevy keeps only for the meshes it culls on the CPU.
    let two = views.2.is_some();
    if own.0 && two {
        if cull.adopted.take().is_some() {
            let entities = cull.instances.iter().filter_map(|e| e.root).flat_map(|r| std::iter::once(r).chain(pieces.get(r).into_iter().flatten().copied())).collect::<Vec<Entity>>();
            for e in entities {
                commands.entity(e).remove::<NoCpuCulling>();
            }
        }
    } else if own.0 {
        // The 3D views drawing the world (render layer 0).
        let world = RenderLayers::layer(0);
        let mut active: Vec<Entity> = cameras.iter().filter(|(_, c, l)| c.is_active && l.is_none_or(|l| l.intersects(&world))).map(|(e, ..)| e).collect();
        active.sort_unstable();
        // Not the flag-8 models' pieces (`crate::render::gs_layer7`): they sit on a
        // render layer no camera sees, which Bevy's GPU-culled meshes don't
        // keep to for a view without render layers of its own (the main
        // camera's), so they'd be drawn in the scene as well as by their pass.
        let (materials, assets) = &unseen;
        let seen = |e: &Entity| materials.get(*e).ok().and_then(|m| assets.get(&m.0)).is_none_or(|m| !m.layer7);
        let entities = || cull.instances.iter().filter_map(|e| e.root).flat_map(|r| std::iter::once(r).chain(pieces.get(r).into_iter().flatten().copied().filter(seen))).collect::<Vec<Entity>>();
        match &cull.adopted {
            None => {
                commands.insert_batch(entities().into_iter().map(|e| (e, NoCpuCulling)).collect::<Vec<_>>());
                cull.adopted = Some(active);
            }
            // Bevy hands a view its meshes out of CPU culling only as they
            // become visible: a view that starts drawing later (the second
            // player's, an inspection camera) would never get those already
            // shown. They go back to Bevy's culling for a frame, and are
            // taken out again the next, for every view to take them anew.
            Some(views) if active.iter().any(|e| !views.contains(e)) => {
                for e in entities() {
                    commands.entity(e).remove::<NoCpuCulling>();
                }
                cull.adopted = None;
            }
            Some(_) => cull.adopted = Some(active),
        }
    }
    // The draw test (`0x229FB8`): the scripts' flags, the streaming.
    let instances = &cull.instances;
    let streamed = |e: &Entry| stream.as_ref().is_none_or(|s| s.instance_drawn(e.stream));
    // The instances whose drawing is their object's (flag 2 off, 4 on) are
    // off the lists: their objects draw them (`wrapper_draw_instance`
    // `0x355D60`), each by its box through the view's box test and its
    // sphere through the occluders alone (`occluders_hide_sphere`).
    // They are all group 1's (Objects, AnimObjects, AnimTeeters, Debounces),
    // which the object groups' draw (`world_draw_object_groups` `0x230630`:
    // groups 1, 5, 6, 2, 3, 4) sends first, its list walked from the head
    // (`objects_draw` `0x354B68`): newest first, by the creation serial, as
    // the group ticks (`Runtime::ticking`).
    // A moved one (a motion modifier) is tested by its object's moving
    // bounds (`+0x164`/`+0x16C`) and no occluder, a still one by its box
    // and sphere from the disc. A MeshAnim of the same group draws its
    // pieces in its place with no test (`meshanim_draw` `0x3522D8`; they
    // are off the lists, shown as `crate::world` shows them).
    let mut sending: Vec<(std::cmp::Reverse<u64>, u32, ObjectTest)> = scripts
        .as_ref()
        .map(|s| {
            s.scripts
                .runtimes
                .iter()
                .flat_map(|(l, rt)| {
                    rt.objects.keys().filter_map(|&id| {
                        let test = if rt.drawn_by_object(id) {
                            rt.moving_bounds(id).and_then(|b| b.first().copied()).map_or(ObjectTest::Still, |(lo, hi)| ObjectTest::Moving(lo, hi))
                        } else if rt.mesh_anims.get(&id).is_some_and(|m| m.flying()) {
                            ObjectTest::None
                        } else {
                            return None;
                        };
                        Some((std::cmp::Reverse(rt.serial_of(id)?), *cull.index.get(&(*l, id))?, test))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    sending.sort_unstable_by_key(|&(n, k, _)| (n, k));
    let mut by_object: Vec<u32> = sending.iter().filter(|(.., t)| *t != ObjectTest::None).map(|&(_, k, _)| k).collect();
    by_object.sort_unstable();
    let drawn = |k: u32| {
        let e = &instances[k as usize];
        (e.root.is_some() && streamed(e) && scripts.as_ref().is_none_or(|s| s.drawn(e.key.0, e.key.1)) && by_object.binary_search(&k).is_err()).then_some(e.bounds)
    };
    cull.next.fill(false);
    let first = views.1.as_ref().map(|v| (&views.0, v));
    let second = views.2.as_ref().map(|(o, v)| (o, v));
    let mut each: Vec<Vec<bool>> = Vec::new();
    // Each view's sending order (`crate::render::gs_sort::SendOrder`).
    for ranks in &mut send.0 {
        ranks.clear();
    }
    for (v, (occluders, view)) in first.map(|f| (0, f)).into_iter().chain(second.map(|s| (1, s))) {
        let list = draw_list(&cull.tree, drawn, view, occluders);
        let ranks = &mut send.0[v];
        ranks.resize(cull.next.len(), crate::render::gs_sort::NOT_SENT);
        let mut mine = vec![false; cull.next.len()];
        let objects = sending.iter().filter(|&&(_, k, test)| {
            let e = &instances[k as usize];
            let b = &e.bounds;
            match test {
                ObjectTest::None => true,
                ObjectTest::Moving(lo, hi) => e.root.is_some() && streamed(e) && ssx3_fx::view::box_test(view, lo, hi) != ssx3_fx::view::BoxTest::Outside,
                ObjectTest::Still => e.root.is_some() && streamed(e) && ssx3_fx::view::box_test(view, b.lo, b.hi) != ssx3_fx::view::BoxTest::Outside && !occluders.hides_sphere(b.centre, b.radius),
            }
        });
        let objects = objects.map(|&(_, k, _)| k);
        // The objects' draws go first: the GameModule's draw sends the
        // object groups (`world_draw_object_groups` `0x230630`, whose
        // wrappers draw their instances) before `world_draw_instance_list`.
        let objects: Vec<u32> = objects.collect();
        for (sent, k) in objects.into_iter().chain(list.drawn().map(|(k, _)| k)).enumerate() {
            cull.next[k as usize] = true;
            mine[k as usize] = true;
            ranks[k as usize] = sent as u32;
        }
        each.push(mine);
    }
    // Each view leaves out what only the other's lists hold.
    if two {
        for (v, mine) in each.iter().enumerate().take(2) {
            let out = mine.iter().zip(&cull.next).enumerate().filter(|(_, (m, n))| **n && !**m).filter_map(|(k, _)| cull.instances[k].root);
            split.roots[v].extend(out);
        }
    }
    for (k, (was, now)) in cull.shown.iter_mut().zip(&cull.next).enumerate() {
        if *was == *now {
            continue;
        }
        *was = *now;
        if let Some(mut v) = cull.instances[k].root.and_then(|r| roots.get_mut(r).ok()) {
            *v = if *now { Visibility::Inherited } else { Visibility::Hidden };
        }
    }
}

/// `SSX3_CULL`: the instances drawn (a piece in view), logged each second.
fn count_drawn(roots: Query<(&crate::world::ScriptInstance, &Children)>, seen: Query<&ViewVisibility>, time: Res<Time>, mut last: Local<f32>, mut frames: Local<(u32, u64)>) {
    let drawn: Vec<(u8, u32)> = roots.iter().filter(|(_, c)| c.iter().any(|p| seen.get(p).is_ok_and(|v| v.get()))).map(|(i, _)| (i.location, i.id)).collect();
    let n = drawn.len();
    if let Some(path) = std::env::var_os("SSX3_CULL_DUMP") {
        let mut keys = drawn.clone();
        keys.sort_unstable();
        let _ = std::fs::write(path, keys.iter().map(|(l, i)| format!("{l} {i}
")).collect::<String>());
    }
    frames.0 += 1;
    frames.1 += n as u64;
    let t = time.elapsed_secs();
    if t - *last >= 1.0 {
        info!("cull: {n} instances drawn ({:.0} a frame over {} frames)", frames.1 as f64 / f64::from(frames.0.max(1)), frames.0);
        *last = t;
        *frames = (0, 0);
    }
}
