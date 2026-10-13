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
//!   shaders light with the game's own sets, `crate::rider_light`;
//!   `--plain`'s light is directional, which isn't clustered), so the
//!   clusters are always empty, and the CPU's binning of nothing costs less
//!   than the GPU passes' setup. (Turning clustering off altogether,
//!   `ClusterConfig::None`, changed the picture, so it stays on.)

use bevy::core_pipeline::schedule::{Core2d, Core3d};
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::light::cluster::GlobalClusterSettings;
use bevy::prelude::*;
use bevy::render::RenderApp;

pub struct EncodingPlugin;

impl Plugin for EncodingPlugin {
    fn build(&self, _: &mut App) {}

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
