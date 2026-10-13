//! The meshes rebuilt every frame by design (the particles, halos, flashes
//! and flags, the terrain's cells as their tessellation changes, the
//! terrain's shadow overlays, the HUD's shapes), and Bevy's two systems
//! that answer a mesh's change.
//!
//! Bevy answers any mesh asset added or modified by visiting every entity
//! with a `Mesh3d` (about 100 000 on a course, the world's pieces):
//! `mark_3d_meshes_as_changed_if_their_assets_changed` to mark those
//! drawing it changed, and `calculate_bounds` to find their bounds again
//! (its `AssetChanged` filter looks each one's handle up). Since something
//! is rebuilt every frame, that was every frame. An entity drawing a mesh
//! rebuilt like that carries [`DynamicMesh`]; a frame whose changed meshes
//! are all such entities' does the same work for those entities alone
//! ([`mark_dynamic`], [`dynamic_bounds`]), any other change sends the frame
//! through Bevy's own systems (put back to run only then, [`MeshChangesPlugin`]). Either way the same entities are marked and
//! the same bounds computed.

use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::camera::visibility::{NoAutoAabb, NoFrustumCulling, VisibilitySystems, calculate_bounds};
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::mesh::mark_3d_meshes_as_changed_if_their_assets_changed;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;

/// An entity whose mesh is rebuilt as it goes (every frame, or whenever
/// its content changes), on a handle of its own kind: only such entities
/// draw it.
#[derive(Component, Clone, Copy, Default)]
pub struct DynamicMesh;

/// This frame's mesh changes: whether Bevy's own systems are to answer
/// them (a mesh changed that isn't a [`DynamicMesh`]'s), else the meshes
/// modified and those added or modified.
#[derive(Resource)]
struct MeshChanges {
    full: bool,
    modified: HashSet<AssetId<Mesh>>,
    changed: HashSet<AssetId<Mesh>>,
    /// The meshes [`DynamicMesh`] entities draw, as last gathered.
    dynamic: HashSet<AssetId<Mesh>>,
}

impl Default for MeshChanges {
    fn default() -> Self {
        MeshChanges { full: true, modified: HashSet::default(), changed: HashSet::default(), dynamic: HashSet::default() }
    }
}

pub struct MeshChangesPlugin;

impl Plugin for MeshChangesPlugin {
    fn build(&self, app: &mut App) {
        let full = |c: Res<MeshChanges>| c.full;
        let targeted = |c: Res<MeshChanges>| !c.full;
        // Bevy's two systems taken out and put back to run only on the
        // frames they're needed; the sets they leave keep the orders
        // others take from them.
        for removed in [
            app.remove_systems_in_set(PostUpdate, mark_3d_meshes_as_changed_if_their_assets_changed, ScheduleCleanupPolicy::RemoveSystemsOnly),
            app.remove_systems_in_set(PostUpdate, calculate_bounds, ScheduleCleanupPolicy::RemoveSystemsOnly),
        ] {
            assert_eq!(removed.ok(), Some(1), "Bevy's mesh change systems not where they were");
        }
        app.init_resource::<MeshChanges>().add_systems(
            PostUpdate,
            (
                mark_dynamic.after(bevy::asset::AssetEventSystems).before(mark_3d_meshes_as_changed_if_their_assets_changed).before(VisibilitySystems::CalculateBounds),
                mark_3d_meshes_as_changed_if_their_assets_changed.run_if(full).after(bevy::asset::AssetEventSystems),
                calculate_bounds.run_if(full).in_set(VisibilitySystems::CalculateBounds),
                dynamic_bounds.run_if(targeted).in_set(VisibilitySystems::CalculateBounds),
            ),
        );
    }
}

/// This frame's mesh events read; when every mesh they name is a
/// [`DynamicMesh`]'s, the entities drawing those modified marked changed
/// (as `mark_3d_meshes_as_changed_if_their_assets_changed` would).
fn mark_dynamic(
    mut events: MessageReader<AssetEvent<Mesh>>,
    mut changes: ResMut<MeshChanges>,
    mut dynamic: Query<&mut Mesh3d, With<DynamicMesh>>,
    flat: Query<&Mesh2d, With<DynamicMesh>>,
) {
    let changes = &mut *changes;
    changes.modified.clear();
    changes.changed.clear();
    for e in events.read() {
        match *e {
            AssetEvent::Modified { id } => {
                changes.modified.insert(id);
                changes.changed.insert(id);
            }
            AssetEvent::Added { id } | AssetEvent::LoadedWithDependencies { id } => {
                changes.changed.insert(id);
            }
            AssetEvent::Removed { id } => {
                changes.dynamic.remove(&id);
            }
            AssetEvent::Unused { .. } => {}
        }
    }
    if changes.changed.is_empty() {
        changes.full = false;
        return;
    }
    // The dynamic entities' meshes, gathered again only when a change
    // names one not yet known.
    if !changes.changed.iter().all(|id| changes.dynamic.contains(id)) {
        changes.dynamic.clear();
        changes.dynamic.extend(dynamic.iter().map(|m| m.0.id()).chain(flat.iter().map(|m| m.0.id())));
    }
    changes.full = !changes.changed.iter().all(|id| changes.dynamic.contains(id));
    if changes.full || changes.modified.is_empty() {
        return;
    }
    for mut mesh in &mut dynamic {
        if changes.modified.contains(&mesh.0.id()) {
            mesh.set_changed();
        }
    }
}

/// `calculate_bounds` for a frame whose changed meshes are all
/// [`DynamicMesh`]es': the new entities' bounds, and again those of the
/// entities whose `Mesh3d` changed or that draw a mesh changed.
#[allow(clippy::type_complexity)]
fn dynamic_bounds(
    mut commands: Commands,
    meshes: Res<Assets<Mesh>>,
    changes: Res<MeshChanges>,
    new_aabb: Query<(Entity, &Mesh3d), (Without<Aabb>, Without<NoFrustumCulling>, Without<NoAutoAabb>)>,
    mut aabbs: ParamSet<(
        Query<(&Mesh3d, &mut Aabb), (Changed<Mesh3d>, Without<NoFrustumCulling>, Without<NoAutoAabb>)>,
        Query<(&Mesh3d, &mut Aabb), (With<DynamicMesh>, Without<NoFrustumCulling>, Without<NoAutoAabb>)>,
    )>,
) {
    for (entity, mesh_handle) in &new_aabb {
        if let Some(mesh) = meshes.get(mesh_handle)
            && let Some(aabb) = mesh.compute_aabb()
        {
            commands.entity(entity).try_insert(aabb);
        }
    }
    aabbs.p0().par_iter_mut().for_each(|(mesh_handle, mut old_aabb)| {
        if let Some(aabb) = meshes.get(mesh_handle).and_then(MeshAabb::compute_aabb) {
            *old_aabb = aabb;
        }
    });
    if changes.changed.is_empty() {
        return;
    }
    for (mesh_handle, mut old_aabb) in &mut aabbs.p1() {
        if changes.changed.contains(&mesh_handle.0.id())
            && let Some(aabb) = meshes.get(mesh_handle).and_then(MeshAabb::compute_aabb)
        {
            *old_aabb = aabb;
        }
    }
}
