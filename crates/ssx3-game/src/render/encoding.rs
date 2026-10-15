//! What the render thread spends a frame on, kept down without changing
//! what is drawn.
//!
//! - The cameras' pass schedules (`Core3d`, `Core2d`) run on the render
//!   thread itself, one system after another. Their systems record commands
//!   and are short (tens of µs) and chained (each pass after the last), so
//!   Bevy's multithreaded executor had nothing to run beside one another
//!   and only handed each to a worker thread, which the main world's systems
//!   (running at the same time) keep busy. In order on the one thread, the
//!   same systems record the same commands, flushed in the same
//!   (topological) order.
//! - Light clustering on the CPU. Bevy bins the point and spot lights,
//!   light probes and decals into each camera's clusters, by default with
//!   compute and raster passes every frame; the port has none of those (its
//!   shaders light with the game's own sets, `crate::render::rider_light`;
//!   `--plain`'s light is directional, which isn't clustered), so the
//!   clusters are always empty, and the CPU's binning of nothing costs less
//!   than the GPU passes' setup. (Turning clustering off altogether,
//!   `ClusterConfig::None`, changed the picture, so it stays on.)
//! - The mesh slabs of the meshes rebuilt every frame are kept
//!   ([`SlabKeepers`]).

use bevy::core_pipeline::schedule::{Core2d, Core3d};
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::light::cluster::GlobalClusterSettings;
use bevy::prelude::*;
use bevy::render::RenderApp;

pub struct EncodingPlugin;

/// For each vertex size and index kind of the meshes rebuilt as they go,
/// a copy of one kept for good, never drawn.
///
/// Bevy keeps meshes' data in slabs, one buffer for many meshes of a vertex
/// size; a mesh modified is freed, then allocated again. A rebuilt mesh
/// alone in its slab (the particles', halos', flags' and shadows' sizes
/// are no world model's) emptied it, the slab and its buffer (a MiB, or
/// more) were dropped, and a new one made, every frame. The copy keeps the
/// slab.
#[derive(Resource, Default)]
struct SlabKeepers {
    kept: bevy::platform::collections::HashSet<(u64, u8)>,
    handles: Vec<Handle<Mesh>>,
}

fn keep_slabs(mut events: MessageReader<AssetEvent<Mesh>>, mut meshes: ResMut<Assets<Mesh>>, mut keepers: ResMut<SlabKeepers>) {
    use bevy::mesh::Indices;
    for e in events.read() {
        let AssetEvent::Modified { id } = *e else { continue };
        let Some(mesh) = meshes.get(id) else { continue };
        if mesh.count_vertices() == 0 {
            continue;
        }
        let key = (mesh.get_vertex_size(), match mesh.indices() {
            None => 0,
            Some(Indices::U16(_)) => 1,
            Some(Indices::U32(_)) => 2,
        });
        if keepers.kept.insert(key) {
            let mut copy = mesh.clone();
            copy.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
            let handle = meshes.add(copy);
            keepers.handles.push(handle);
        }
    }
}

impl Plugin for EncodingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SlabKeepers>().add_systems(Last, keep_slabs);
    }

    fn finish(&self, app: &mut App) {
        // Set by `PbrPlugin::finish`, before this one's.
        if let Some(mut settings) = app.world_mut().get_resource_mut::<GlobalClusterSettings>() {
            settings.gpu_clustering = None;
        }
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app.edit_schedule(Core3d, |s| {
            s.set_executor(SingleThreadedExecutor::new());
        });
        render_app.edit_schedule(Core2d, |s| {
            s.set_executor(SingleThreadedExecutor::new());
        });
    }
}
