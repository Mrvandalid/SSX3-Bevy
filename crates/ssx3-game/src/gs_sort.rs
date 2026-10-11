//! The sorted bucket's depth key (`docs/code/render.md`, *Draw records*).
//!
//! The game draws its sorted (blended) records far to near by a key, not by
//! each mesh's own place: a world model's mesh takes its object's origin
//! (`gfx_draw_model` `0x37DD78`, at `0x37EED8`: the object's matrix's
//! translation), a rider's every part the root bone's (`gfx_draw_character`
//! `0x37A150`, at `0x37A23C`: the palette's first matrix), through the view's
//! clip matrix (`gfx+0x58A0`); its w (the depth in cm) × 1023/40000
//! (`gfx+0x592C`, set by `render_set_projection` from `0x4A02C8`), held to
//! 0–1023 (`gfx+0x5920`) and truncated (`VFTOI0`): 39 cm a step. A rider's key
//! is then 16 more, at most 0x400: the riders sort 6.26 m farther than they
//! are, so they go down before a blended model about them (the start gate's
//! glass in front of a rider's hair) and the model blends over them. On an
//! equal key the models (kind 3) come before the riders (kind 6).
//!
//! Bevy sorts its blended draws by each mesh's box's centre: this re-sorts
//! the [`Transparent3d`] phase after Bevy's sort, giving the meshes marked
//! with a [`SortPoint`] the distance of their key (back in metres), the
//! material's own bias (a failing pass's [`crate::gs`] `FB_ONLY_BIAS`) kept.
//! The other blended draws keep Bevy's distances.

use bevy::core_pipeline::core_3d::{Transparent3d, TransparentSortingInfo3d};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_phase::{ViewSortedRenderPhases, sort_phase_system};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};

/// Where a sorted mesh takes its depth key from.
#[derive(Component, Clone, Copy, Debug)]
pub enum SortPoint {
    /// A world model's mesh: its object's origin, in the mesh entity's own
    /// space.
    Object(Vec3),
    /// A rider's part: the root bone (this joint's origin), 16 farther.
    Rider(Entity),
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

/// Each marked mesh's key point in world space and whether it is a rider's.
#[derive(Resource, Default)]
struct SortKeys(HashMap<MainEntity, (Vec3, bool)>);

fn extract(mut keys: ResMut<SortKeys>, points: Extract<Query<(Entity, &SortPoint, &GlobalTransform, &ViewVisibility)>>, globals: Extract<Query<&GlobalTransform>>) {
    keys.0.clear();
    for (entity, point, global, visible) in &points {
        if !visible.get() {
            continue;
        }
        let at = match *point {
            SortPoint::Object(local) => (global.transform_point(local), false),
            SortPoint::Rider(joint) => match globals.get(joint) {
                Ok(g) => (g.translation(), true),
                Err(_) => (global.translation(), true),
            },
        };
        keys.0.insert(MainEntity::from(entity), at);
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

/// Bevy's sort distance (view z, ascending: far first) for a key: the key's
/// depth back in metres, a rider's a hair nearer so that a model of the same
/// key goes first.
fn key_distance(key: u32, rider: bool) -> f32 {
    -(key as f32) / (100.0 * KEY_SCALE) + if rider { 1e-3 } else { 0.0 }
}

fn resort(views: Query<&ExtractedView>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>, keys: Res<SortKeys>) {
    if keys.0.is_empty() {
        return;
    }
    for view in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else { continue };
        let range = view.rangefinder3d();
        let mut changed = false;
        for item in phase.items.values_mut() {
            let Some(&(at, rider)) = keys.0.get(&item.entity.1) else { continue };
            let TransparentSortingInfo3d::Sorted { depth_bias, .. } = item.sorting_info else { continue };
            item.distance = key_distance(depth_key(-range.distance(&at), rider), rider) + depth_bias;
            changed = true;
        }
        if changed {
            phase.sort();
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
        // A rider at the glass's key + 16 goes after it; one step farther, before.
        assert!(key_distance(20, true) > key_distance(20, false));
        assert!(key_distance(21, true) < key_distance(20, false));
    }
}
