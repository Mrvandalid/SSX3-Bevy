//! The frame's layers about the board trails (`docs/code/render.md`, *The
//! frame*, *Which layer draws what*).
//!
//! The game sends its draw records by layer first (`render_sort_key`
//! `0x363D08`): the sky on 0, the terrain and its shadow pass on 2, the
//! trails on 3 (`trail_draw` `0x3869C8`), then layer 4: the world's models,
//! the riders (`riders_draw` `0x1291E0` runs with the GameModule's draw
//! having set the state's layer to 4, `0x22BC10`, and `gfx_draw_character`
//! `0x37A150` keeps it) and the sparkles. The trails clear the depth to the
//! far plane under their footprint, so whatever lies in the groove must come
//! after them: the rider's board and legs.
//!
//! Bevy draws its opaque phase, then its blended one. Here the blended
//! phase's first stretch, the draws on layers below 3 (the sky,
//! [`crate::gs::SkyMaterial`], and the riders' shadows on the terrain,
//! [`crate::gs::TerrainShadowMaterial`], sorted far ahead of the rest by
//! their depth bias), is drawn on its own straight after the opaque phase,
//! then the trails ([`crate::trail::TrailPass`]), then Bevy's blended pass
//! the rest, with that stretch hidden from it for the frame. The riders'
//! opaque parts are in the blended phase too
//! ([`crate::gs::RiderMaterial`], sorted just after the split), so they
//! come after the trails as the game's layer 4 does. The world's opaque
//! models stay in Bevy's opaque phase, before the trails
//! (`docs/deviations.md`, *Board trails*).

use bevy::core_pipeline::core_3d::{Transparent3d, main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_phase::{PhaseItem, SortedRenderPhase, ViewSortedRenderPhases};
use bevy::render::render_resource::{RenderPassDescriptor, StoreOp};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::view::{ExtractedView, RetainedViewEntity, ViewDepthTexture, ViewTarget};
use bevy::render::RenderApp;
use std::ops::Range;

/// The blended phase's sort distance (metres, ascending: drawn first) below
/// which a draw is on a layer under the trails' 3. The sky's bias is −10⁶,
/// the terrain shadow's −9 × 10⁵, the riders' opaque parts' [`RIDER_OPAQUE`].
const SPLIT: f32 = -8.5e5;

/// The riders' opaque parts' depth bias: first of layer 4 in the blended
/// phase (the game's opaque bucket before its sorted one), after the split.
pub const RIDER_OPAQUE: f32 = -8.0e5;

pub struct GsLayersPlugin;

impl Plugin for GsLayersPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app.init_resource::<Hidden>().add_systems(
            Core3d,
            (
                under_trails_pass.after(main_opaque_pass_3d).before(crate::trail::TrailPass),
                hide_under_trails.after(crate::trail::TrailPass).before(main_transparent_pass_3d),
                restore_under_trails.after(main_transparent_pass_3d),
            )
                .in_set(Core3dSystems::MainPass),
        );
    }
}

/// How many of the phase's draws (whole batches) lie under the trails.
fn under_trails(phase: &SortedRenderPhase<Transparent3d>) -> usize {
    let mut k = 0;
    while let Some((_, item)) = phase.items.get_index(k) {
        if item.distance >= SPLIT {
            break;
        }
        k += item.batch_range().len().max(1);
    }
    k.min(phase.items.len())
}

/// The blended phase's draws under the trails, after the opaque phase.
fn under_trails_pass(
    world: &World,
    view: ViewQuery<(&ExtractedCamera, &ExtractedView, &ViewTarget, &ViewDepthTexture)>,
    phases: Res<ViewSortedRenderPhases<Transparent3d>>,
    mut ctx: RenderContext,
) {
    let view_entity = view.entity();
    let (camera, extracted, target, depth) = view.into_inner();
    let Some(phase) = phases.get(&extracted.retained_view_entity) else { return };
    let k = under_trails(phase);
    if k == 0 {
        return;
    }
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("under_trails_pass"),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        ..default()
    });
    crate::views::set_viewport(&mut pass, Some(camera));
    if let Err(err) = phase.render_range(&mut pass, world, view_entity, ..k) {
        error!("the blended draws under the trails: {err:?}");
    }
}

/// The draws [`under_trails_pass`] made, hidden from Bevy's blended pass
/// (their batches emptied) and put back after it.
#[derive(Resource, Default)]
struct Hidden(Vec<(RetainedViewEntity, Vec<Range<u32>>)>);

fn hide_under_trails(view: ViewQuery<&ExtractedView>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>, mut hidden: ResMut<Hidden>) {
    let key = view.into_inner().retained_view_entity;
    let Some(phase) = phases.get_mut(&key) else { return };
    let k = under_trails(phase);
    if k == 0 {
        return;
    }
    let ranges = phase.items.values_mut().take(k).map(|item| std::mem::replace(item.batch_range_mut(), 0..0)).collect();
    hidden.0.push((key, ranges));
}

fn restore_under_trails(view: ViewQuery<&ExtractedView>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>, mut hidden: ResMut<Hidden>) {
    let key = view.into_inner().retained_view_entity;
    let Some(at) = hidden.0.iter().position(|(k, _)| *k == key) else { return };
    let (_, ranges) = hidden.0.swap_remove(at);
    let Some(phase) = phases.get_mut(&key) else { return };
    for (item, range) in phase.items.values_mut().zip(ranges) {
        *item.batch_range_mut() = range;
    }
}
