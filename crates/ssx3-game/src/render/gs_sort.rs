//! The draw records' order (`docs/code/render.md`, *Draw records*).
//!
//! The game sends its records by a key (`render_sort_key` `0x363D08`): the
//! layer, then the bucket (opaque 0x3FF, alpha-tested 0x3FE, sorted the
//! depth key, descending: far first), then the render kind's rank (kind 5
//! → 6, 2 → 5, 1 → 4, 3 → 3, 6 and 7 → 2, 4 and 8 → 1, descending), then
//! the texture pair's bits (the first texture, the second's low four bits
//! ORed in at bit 6, ten bits, descending).
//!
//! The sorted bucket's depth key is not each mesh's own place: a world
//! model's mesh takes its object's origin (`gfx_draw_model` `0x37DD78`, at
//! `0x37EED8`: the object's matrix's translation), a rider's every part the
//! root bone's (`gfx_draw_character` `0x37A150`, at `0x37A23C`: the
//! palette's first matrix), through the view's clip matrix (`gfx+0x58A0`);
//! its w (the depth in cm) × 1023/40000 (`gfx+0x592C`, set by
//! `render_set_projection` from `0x4A02C8`), held to 0–1023 (`gfx+0x5920`)
//! and truncated (`VFTOI0`): 39 cm a step. A rider's key is then 16 more,
//! at most 0x400: the riders sort 6.26 m farther than they are, so they go
//! down before a blended model about them (the start gate's glass in front
//! of a rider's hair) and the model blends over them. The key's field is
//! ten bits: a rider's 0x400 spills into the layer's bits (layer 4's are
//! odd there already) and leaves 0 in the bucket's, the nearest place.
//!
//! Bevy sorts its blended draws by each mesh's box's centre: this re-sorts
//! the [`Transparent3d`] phase after Bevy's sort. A mesh marked with a
//! [`SortPoint`] takes its bucket's place (the material's band, its depth
//! bias rounded to the thousand: [`crate::render::gs_layers::RIDER_OPAQUE`] for the
//! opaque bucket's blended draws, [`crate::render::gs`]'s tested bucket, 0 for the
//! sorted one) plus, in the sorted bucket, its key's distance back in
//! metres; ties go by the kind's rank and the texture as the game's, then
//! by the mesh's place among the records of one state and texture (the
//! order they were made in) and the pass (the material's bias's
//! hundredths: a failing pixels' or a carry's draw after its mesh's). The
//! other blended draws keep Bevy's distances.
//!
//! A world model's mesh's place among the records of one state and texture
//! is its instance's in the frame's draw lists ([`SendOrder`], filled by
//! `crate::render::cull`: the unclipped list, then the clipped, each in the
//! walk's order, a node's instances newest first), then its own in the
//! model: the order `world_draw_instance_list` makes them in. Bevy bins the
//! opaque bucket's models (the alpha-mask phase, a bin a mesh in a
//! material) and sorts the bins by its pipelines' ids; [`order_bins`] puts
//! each bin's instances in that order and the bins by texture, then their
//! first's place in it: two instances placed on one spot (the disc has
//! many) tie on every pixel, and the game's GEQUAL keeps the last one sent.
//!
//! The cameras draw directly (`NoIndirectDrawing`, [`direct_draws`]): with
//! Bevy's indirect draws its GPU culling packs a draw's instances by an
//! atomic counter, in whatever order the GPU's threads run, so two tied
//! instances of one mesh went down in an order that changed from run to
//! run.

use bevy::core_pipeline::core_3d::{AlphaMask3d, Transparent3d, TransparentSortingInfo3d};
use bevy::math::FloatOrd;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::batching::sort_binned_render_phase;
use bevy::render::render_phase::{BinnedRenderPhaseType, InputUniformIndex, ViewBinnedRenderPhases, ViewSortedRenderPhases, sort_phase_system};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::{ExtractedView, NoIndirectDrawing};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};

/// Where a marked mesh takes its depth key from.
#[derive(Clone, Copy, Debug)]
pub enum SortAt {
    /// A world model's mesh: its object's origin, in the mesh entity's own
    /// space.
    Object(Vec3),
    /// A rider's part: the root bone (this joint's origin), 16 farther.
    Rider(Entity),
    /// A bucket with no depth key (opaque, alpha-tested).
    Unkeyed,
}

/// A blended mesh's place in the game's order.
#[derive(Component, Clone, Copy, Debug)]
pub struct SortPoint {
    pub at: SortAt,
    /// The render kind (3 models, 6 riders).
    pub kind: u8,
    /// The texture pair's bits ([`texture_bits`]).
    pub texture: u16,
    /// Its place among the records of one state and texture: the mesh's in
    /// its model, in load order.
    pub order: u32,
}

impl SortPoint {
    /// A world model's mesh (kind 3).
    pub fn model(at: SortAt, texture: u16, order: u32) -> Self {
        SortPoint { at, kind: 3, texture, order }
    }

    /// A rider's part (kind 6).
    pub fn rider(joint: Entity, texture: u16, order: u32) -> Self {
        SortPoint { at: SortAt::Rider(joint), kind: 6, texture, order }
    }

    /// The object's origin a world model's mesh sorts by, if keyed.
    pub fn object(&self) -> Option<Vec3> {
        match self.at {
            SortAt::Object(p) => Some(p),
            _ => None,
        }
    }
}

/// The key's texture bits (`render_sort_key`): the first texture (0 when
/// none), the second's low four bits ORed in at bit 6 (none when −1), ten
/// bits.
pub fn texture_bits(first: i16, second: i16) -> u16 {
    let mut t = if first >= 0 { first as u16 } else { 0 };
    if second >= 0 {
        t |= (second as u16 & 0xF) << 6;
    }
    t & 0x3FF
}

/// The render kind's rank (`render_sort_key`'s switch).
pub fn kind_rank(kind: u8) -> u8 {
    match kind {
        1 => 4,
        2 => 5,
        3 => 3,
        4 | 8 => 1,
        5 => 6,
        6 | 7 => 2,
        _ => 0,
    }
}

pub struct GsSortPlugin;

impl Plugin for GsSortPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SendOrder>().add_systems(PostUpdate, direct_draws);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<SortKeys>()
            .init_resource::<Sending>()
            .add_systems(ExtractSchedule, (extract, extract_sending))
            .add_systems(Render, (resort.after(sort_phase_system::<Transparent3d>), order_bins.after(sort_binned_render_phase::<AlphaMask3d>)).in_set(RenderSystems::PhaseSort));
    }
}

/// A world model's mesh: its instance's place in the world's list (which
/// [`SendOrder`] gives the frame's sending order of), its texture pair's
/// bits ([`texture_bits`]) and its place in the model.
#[derive(Component, Clone, Copy, Debug)]
pub struct OfInstance {
    pub instance: u32,
    pub texture: u16,
    pub piece: u16,
}

/// Each view's instance draw lists this frame (`crate::render::cull`; the
/// second view's empty without one): by an instance's place in the world's
/// list, its place in the records sent, [`NOT_SENT`] for one not on them.
#[derive(Resource, Default)]
pub struct SendOrder(pub [Vec<u32>; 2]);

/// An instance the lists don't hold (one its scripts moved, which Bevy's
/// culling draws instead): sent after those they do, by its place in the
/// world's list.
pub const NOT_SENT: u32 = u32::MAX;

/// The instance's bits in a world model mesh's [`SortPoint::order`] (12–30).
const INSTANCE_MAX: u32 = (1 << 19) - 1;

/// A world model's mesh's [`SortPoint::order`]: its instance's place in the
/// world's list (which [`resort`] replaces with the frame's sending order)
/// above its own in the model. Bit 31 is left to the late models
/// (`crate::world`'s `LATE_ORDER`).
pub fn model_order(instance: usize, piece: usize) -> u32 {
    ((instance as u32).min(INSTANCE_MAX) << 12) | (piece as u32).min(0xFFF)
}

/// An instance's place in a view's sending order (`ranks`, [`SendOrder`]).
fn sent(ranks: &[u32], instance: u32) -> u32 {
    match ranks.get(instance as usize) {
        Some(&r) if r != NOT_SENT => r,
        // After the lists' (at most 2,048 + 1,024 and the objects').
        _ => (1 << 16) + instance,
    }
    .min(INSTANCE_MAX)
}

/// The cameras draw directly, their instances in the phases' order.
fn direct_draws(mut commands: Commands, cameras: Query<Entity, (With<Camera>, Without<NoIndirectDrawing>)>) {
    for camera in &cameras {
        commands.entity(camera).insert(NoIndirectDrawing);
    }
}

/// The render world's copy: each world model mesh's [`OfInstance`], and the
/// views' sending orders.
#[derive(Resource, Default)]
struct Sending {
    of: HashMap<MainEntity, OfInstance>,
    ranks: [Vec<u32>; 2],
}

fn extract_sending(mut sending: ResMut<Sending>, added: Extract<Query<(Entity, &OfInstance), Added<OfInstance>>>, order: Extract<Res<SendOrder>>) {
    for (entity, &of) in &added {
        sending.of.insert(MainEntity::from(entity), of);
    }
    for (mine, theirs) in sending.ranks.iter_mut().zip(&order.0) {
        mine.clone_from(theirs);
    }
}

/// A world model mesh's place in the opaque bucket (`render_sort_key`, all
/// kind 3 there): its texture bits descending, then the order made in (its
/// instance's place in the sending order, then its own in the model).
fn opaque_key(of: &OfInstance, ranks: &[u32]) -> (u16, u32, u16) {
    (0x3FF - (of.texture & 0x3FF), sent(ranks, of.instance), of.piece)
}

/// The alpha-mask phase (the opaque bucket's models) in the game's order:
/// each bin's instances (one mesh, one material) in the order the lists
/// send them, a bin out of that order emptied and filled again in it; then
/// the bins by [`opaque_key`] of their first, after Bevy's sort (by its
/// pipelines' ids, the order they were made in), what isn't a world model's
/// mesh last, as Bevy put it.
fn order_bins(views: Query<(&ExtractedView, Has<crate::views::SecondView>)>, mut phases: ResMut<ViewBinnedRenderPhases<AlphaMask3d>>, sending: Res<Sending>) {
    if sending.of.is_empty() {
        return;
    }
    for (view, second) in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else { continue };
        let ranks = &sending.ranks[usize::from(second)];
        let key = |e: &MainEntity| sending.of.get(e).map(|of| opaque_key(of, ranks));
        let after = |k: Option<(u16, u32, u16)>| (k.is_none(), k);
        let mut wrong = Vec::new();
        for ((set, bin), meshes) in &phase.batchable_meshes {
            let entities = meshes.entities();
            if entities.len() > 1 && !entities.keys().map(|e| after(key(e))).is_sorted() {
                let mut all: Vec<(MainEntity, InputUniformIndex)> = entities.iter().map(|(&e, &i)| (e, i)).collect();
                all.sort_by_key(|(e, _)| after(key(e)));
                wrong.push((set.clone(), bin.clone(), all));
            }
        }
        for (set, bin, all) in wrong {
            for &(e, _) in &all {
                phase.remove(e);
            }
            for (e, i) in all {
                phase.add(set.clone(), bin.clone(), (Entity::PLACEHOLDER, e), i, BinnedRenderPhaseType::BatchableMesh);
            }
        }
        phase.batchable_meshes.sort_by_cached_key(|_, meshes| after(meshes.entities().keys().next().and_then(key)));
    }
}

/// A marked mesh's key point in world space (none unkeyed), whether it is
/// a rider's, and its ties' order ([`ties`]).
#[derive(Clone, Copy)]
struct Marked {
    at: Option<Vec3>,
    rider: bool,
    ties: u64,
    /// A world model's mesh's instance ([`OfInstance`]).
    instance: Option<u32>,
}

#[derive(Resource, Default)]
struct SortKeys(HashMap<MainEntity, Marked>);

/// The ties' order, ascending: the rank and the texture descending, then
/// the mesh's place.
fn ties(point: &SortPoint) -> u64 {
    (u64::from(7 - kind_rank(point.kind).min(7)) << 42) | (u64::from(0x3FF - (point.texture & 0x3FF)) << 32) | u64::from(point.order)
}

#[allow(clippy::type_complexity)]
fn extract(mut keys: ResMut<SortKeys>, points: Extract<Query<(Entity, &SortPoint, &GlobalTransform, &ViewVisibility, Option<&OfInstance>)>>, globals: Extract<Query<&GlobalTransform>>) {
    keys.0.clear();
    for (entity, point, global, visible, instance) in &points {
        if !visible.get() {
            continue;
        }
        let (at, rider) = match point.at {
            SortAt::Object(local) => (Some(global.transform_point(local)), false),
            SortAt::Rider(joint) => (Some(globals.get(joint).map_or(global.translation(), |g| g.translation())), true),
            SortAt::Unkeyed => (None, point.kind == 6),
        };
        keys.0.insert(MainEntity::from(entity), Marked { at, rider, ties: ties(point), instance: instance.map(|i| i.instance) });
    }
}

/// The depth-key scale (`0x4A02C8`, 1023/40000) and its ceiling (`0x4A02C4`).
const KEY_SCALE: f32 = 0.025_575;
const KEY_MAX: f32 = 1023.0;

/// The game's key for a point `depth` metres in front of the eye.
pub fn depth_key(depth: f32, rider: bool) -> u32 {
    // VFTOI0 truncates; the clamp comes first.
    let key = (depth * 100.0 * KEY_SCALE).clamp(0.0, KEY_MAX) as u32;
    if rider { (key + 16).min(0x400) } else { key }
}

/// Bevy's sort distance (view z, ascending: far first) for a key: the
/// bucket's ten bits of it (a rider's 0x400 leaves 0) back in metres.
fn key_distance(key: u32) -> f32 {
    -((key & 0x3FF) as f32) / (100.0 * KEY_SCALE)
}

/// A material's depth bias split into its bucket's band (thousands) and its
/// pass (hundredths: [`crate::render::gs`]'s failing and carry draws).
fn band_and_pass(depth_bias: f32) -> (f32, u8) {
    let band = (depth_bias / 1000.0).round() * 1000.0;
    (band, ((depth_bias - band) * 100.0).round().clamp(0.0, 255.0) as u8)
}

fn resort(views: Query<(&ExtractedView, Has<crate::views::SecondView>)>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>, keys: Res<SortKeys>, sending: Res<Sending>, mut ties_of: Local<HashMap<MainEntity, (u64, u8)>>) {
    if keys.0.is_empty() {
        return;
    }
    for (view, second) in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else { continue };
        let range = view.rangefinder3d();
        let ranks = &sending.ranks[usize::from(second)];
        ties_of.clear();
        for item in phase.items.values_mut() {
            let Some(marked) = keys.0.get(&item.entity.1) else { continue };
            let TransparentSortingInfo3d::Sorted { depth_bias, .. } = item.sorting_info else { continue };
            let (band, pass) = band_and_pass(depth_bias);
            // Only the sorted bucket (band 0) has a depth key.
            let keyed = marked.at.filter(|_| band == 0.0);
            item.distance = band + keyed.map_or(0.0, |at| key_distance(depth_key(-range.distance(&at), marked.rider)));
            // A world model's mesh: its instance's place in this view's
            // sending order for its place in the world's list.
            let ties = marked.instance.map_or(marked.ties, |k| (marked.ties & !(u64::from(INSTANCE_MAX) << 12)) | (u64::from(sent(ranks, k)) << 12));
            ties_of.insert(item.entity.1, (ties, pass));
        }
        if !ties_of.is_empty() {
            phase.items.sort_by_cached_key(|_, item| (FloatOrd(item.distance), ties_of.get(&item.entity.1).copied().unwrap_or((0, 0))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(KEY_SCALE.to_bits(), 0x3CD1_82AA);
        // 39.1 cm a step, truncated.
        assert_eq!(depth_key(0.39, false), 0);
        assert_eq!(depth_key(0.40, false), 1);
        assert_eq!(depth_key(-5.0, false), 0);
        assert_eq!(depth_key(1000.0, false), 1023);
        // A rider 16 farther, at most 0x400.
        assert_eq!(depth_key(0.40, true), 17);
        assert_eq!(depth_key(1000.0, true), 0x400);
        // Far first.
        assert!(key_distance(37) < key_distance(36));
        // 0x400 leaves the bucket's bits 0: the nearest place.
        assert_eq!(key_distance(0x400), key_distance(0));
    }

    #[test]
    fn ties_by_rank_then_texture() {
        let model = |t, o| ties(&SortPoint::model(SortAt::Unkeyed, t, o));
        let rider = |t, o| ties(&SortPoint::rider(Entity::PLACEHOLDER, t, o));
        // On an equal key the models (rank 3) before the riders (rank 2).
        assert!(model(0, 9) < rider(0x3FF, 0));
        // The texture descending, then the mesh's place.
        assert!(model(200, 5) < model(100, 0));
        assert!(model(100, 0) < model(100, 1));
    }

    #[test]
    fn texture_pair() {
        assert_eq!(texture_bits(-1, -1), 0);
        assert_eq!(texture_bits(161, -1), 161);
        // The second's low four bits ORed in at bit 6.
        assert_eq!(texture_bits(152, 50), 152 | (2 << 6));
        assert_eq!(texture_bits(0x7FF, -1), 0x3FF);
    }

    #[test]
    fn sending_order() {
        // Instance 2 sent first, then 0; 1 not on the lists: after them.
        let ranks = [1, NOT_SENT, 0];
        assert!(sent(&ranks, 2) < sent(&ranks, 0));
        assert!(sent(&ranks, 0) < sent(&ranks, 1));
        assert!(sent(&ranks, 1) < sent(&ranks, 3));
        // The opaque bucket: the texture descending, then the order sent,
        // then the piece.
        let of = |instance, texture, piece| opaque_key(&OfInstance { instance, texture, piece }, &ranks);
        assert!(of(0, 200, 0) < of(2, 100, 0));
        assert!(of(2, 100, 1) < of(0, 100, 0));
        assert!(of(2, 100, 0) < of(2, 100, 1));
        // The instance's bits of a model's order, under the late models' bit.
        assert_eq!(model_order(5, 3), 5 << 12 | 3);
        assert_eq!(model_order(1 << 20, 0) & 1 << 31, 0);
    }

    #[test]
    fn bands() {
        assert_eq!(band_and_pass(0.0), (0.0, 0));
        assert_eq!(band_and_pass(0.02), (0.0, 2));
        assert_eq!(band_and_pass(-5.0e4 + 0.01), (-5.0e4, 1));
        assert_eq!(band_and_pass(-1.0e5 + 0.02).1, 2);
        assert_eq!(band_and_pass(-6.0e4 + 0.02), (-6.0e4, 2));
    }
}
