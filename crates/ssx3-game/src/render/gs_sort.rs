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
//! by the mesh's place in its model (the records of one state and texture
//! in the order they were made) and the pass (the material's bias's
//! hundredths: a failing pixels' or a carry's draw after its mesh's). The
//! other blended draws keep Bevy's distances.

use bevy::core_pipeline::core_3d::{Transparent3d, TransparentSortingInfo3d};
use bevy::math::FloatOrd;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_phase::{ViewSortedRenderPhases, sort_phase_system};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;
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
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<SortKeys>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, resort.in_set(RenderSystems::PhaseSort).after(sort_phase_system::<Transparent3d>));
    }
}

/// A marked mesh's key point in world space (none unkeyed), whether it is
/// a rider's, and its ties' order ([`ties`]).
#[derive(Clone, Copy)]
struct Marked {
    at: Option<Vec3>,
    rider: bool,
    ties: u64,
}

#[derive(Resource, Default)]
struct SortKeys(HashMap<MainEntity, Marked>);

/// The ties' order, ascending: the rank and the texture descending, then
/// the mesh's place.
fn ties(point: &SortPoint) -> u64 {
    (u64::from(7 - kind_rank(point.kind).min(7)) << 42) | (u64::from(0x3FF - (point.texture & 0x3FF)) << 32) | u64::from(point.order)
}

fn extract(mut keys: ResMut<SortKeys>, points: Extract<Query<(Entity, &SortPoint, &GlobalTransform, &ViewVisibility)>>, globals: Extract<Query<&GlobalTransform>>) {
    keys.0.clear();
    for (entity, point, global, visible) in &points {
        if !visible.get() {
            continue;
        }
        let (at, rider) = match point.at {
            SortAt::Object(local) => (Some(global.transform_point(local)), false),
            SortAt::Rider(joint) => (Some(globals.get(joint).map_or(global.translation(), |g| g.translation())), true),
            SortAt::Unkeyed => (None, point.kind == 6),
        };
        keys.0.insert(MainEntity::from(entity), Marked { at, rider, ties: ties(point) });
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

fn resort(views: Query<&ExtractedView>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>, keys: Res<SortKeys>, mut ties_of: Local<HashMap<MainEntity, (u64, u8)>>) {
    if keys.0.is_empty() {
        return;
    }
    for view in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else { continue };
        let range = view.rangefinder3d();
        ties_of.clear();
        for item in phase.items.values_mut() {
            let Some(marked) = keys.0.get(&item.entity.1) else { continue };
            let TransparentSortingInfo3d::Sorted { depth_bias, .. } = item.sorting_info else { continue };
            let (band, pass) = band_and_pass(depth_bias);
            // Only the sorted bucket (band 0) has a depth key.
            let keyed = marked.at.filter(|_| band == 0.0);
            item.distance = band + keyed.map_or(0.0, |at| key_distance(depth_key(-range.distance(&at), marked.rider)));
            ties_of.insert(item.entity.1, (marked.ties, pass));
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
    fn bands() {
        assert_eq!(band_and_pass(0.0), (0.0, 0));
        assert_eq!(band_and_pass(0.02), (0.0, 2));
        assert_eq!(band_and_pass(-5.0e4 + 0.01), (-5.0e4, 1));
        assert_eq!(band_and_pass(-1.0e5 + 0.02).1, 2);
        assert_eq!(band_and_pass(-6.0e4 + 0.02), (-6.0e4, 2));
    }
}
