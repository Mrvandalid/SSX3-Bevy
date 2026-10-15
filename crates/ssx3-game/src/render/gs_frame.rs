//! The draws that read the frame: a blend that carries past the source
//! (`docs/code/render.md`, *Render states and the GS*; `crate::render::gs`'s
//! `ModelMaterial::carry` and `UnlitMaterial::carry`).
//!
//! The GS blends in the frame's integers, (A − B) × C >> 7 + D, the
//! product shifted down (truncated) and the sum held to 0–255 (COLCLAMP).
//! Mode 5's C, As, runs to 0xFF, so past 0x80 the blend takes a part of Cd
//! off: Cs × As − Cd × (As − 0x80), a factor below zero, which a GPU's
//! fixed blend can't make on an 8-bit target (its factors and the shader's
//! output are held to 0–1 before the blend). Such a pixel is drawn by the
//! carry's draw in the shader, reading Cd from a copy of the frame taken
//! just before that draw: the GS's own arithmetic on the frame's values.
//!
//! Bevy draws its blended phase in one pass. When a draw of the phase
//! reads the frame ([`ReadsFrame`]), this draws the phase itself, in
//! stretches: each one that reads the frame starts a new pass, after the
//! frame (the resolved one, with MSAA) is copied into the view's
//! transmission texture (bound to every mesh's view group, binding 24,
//! `bevy_pbr`'s `ViewTransmissionTexture`); the draws are then hidden from
//! Bevy's own pass and put back after it. With no such draw in view the
//! phase is left to Bevy (nothing copied). A draw's own triangles all read
//! the one copy, so where a mesh covers a pixel twice the second reads the
//! frame as it was before the first (`docs/deviations.md`, *Blending*).

use bevy::core_pipeline::core_3d::{Transparent3d, main_transparent_pass_3d};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::pbr::ViewTransmissionTexture;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_phase::{PhaseItem, ViewSortedRenderPhases};
use bevy::render::render_resource::{Extent3d, FilterMode, RenderPassDescriptor, SamplerDescriptor, StoreOp, TextureDescriptor, TextureDimension, TextureUsages};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::sync_world::MainEntity;
use bevy::render::texture::TextureCache;
use bevy::render::view::{ExtractedView, RetainedViewEntity, ViewDepthTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};
use std::ops::Range;

/// A mesh whose draw blends in the shader from a copy of the frame (a
/// carry's draw).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct ReadsFrame;

pub struct GsFramePlugin;

impl Plugin for GsFramePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, mark);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<Readers>()
            .init_resource::<Hidden>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, prepare_copies.in_set(RenderSystems::PrepareResources))
            .add_systems(
                Core3d,
                (
                    (stretches_pass, hide).chain().after(crate::render::gs_layers::LayersSet).before(main_transparent_pass_3d),
                    restore.after(main_transparent_pass_3d).before(crate::render::gs_layers::RestoreSet),
                )
                    .in_set(Core3dSystems::MainPass),
            );
    }
}

/// Marks the meshes drawn with a carry's material.
#[allow(clippy::type_complexity)]
fn mark(
    mut commands: Commands,
    models: Res<Assets<crate::render::gs::ModelMaterial>>,
    unlit: Res<Assets<crate::render::gs::UnlitMaterial>>,
    changed_models: Query<(Entity, &MeshMaterial3d<crate::render::gs::ModelMaterial>, Has<ReadsFrame>), Changed<MeshMaterial3d<crate::render::gs::ModelMaterial>>>,
    changed_unlit: Query<(Entity, &MeshMaterial3d<crate::render::gs::UnlitMaterial>, Has<ReadsFrame>), Changed<MeshMaterial3d<crate::render::gs::UnlitMaterial>>>,
) {
    let mut set = |e: Entity, reads: bool, has: bool| {
        if reads != has {
            if reads {
                commands.entity(e).insert(ReadsFrame);
            } else {
                commands.entity(e).remove::<ReadsFrame>();
            }
        }
    };
    for (e, m, has) in &changed_models {
        set(e, models.get(&m.0).is_some_and(|m| m.carry), has);
    }
    for (e, m, has) in &changed_unlit {
        set(e, unlit.get(&m.0).is_some_and(|m| m.carry), has);
    }
}

/// The visible draws that read the frame.
#[derive(Resource, Default)]
struct Readers(HashSet<MainEntity>);

fn extract(mut readers: ResMut<Readers>, marked: Extract<Query<(Entity, &ViewVisibility), With<ReadsFrame>>>) {
    readers.0.clear();
    readers.0.extend(marked.iter().filter(|(_, v)| v.get()).map(|(e, _)| MainEntity::from(e)));
}

/// The frame's copy for the views when a draw reading it is in view.
fn prepare_copies(
    mut commands: Commands,
    readers: Res<Readers>,
    mut cache: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    views: Query<(Entity, &ExtractedCamera, &ExtractedView)>,
) {
    if readers.0.is_empty() {
        return;
    }
    for (entity, camera, view) in &views {
        let Some(size) = camera.physical_target_size else { continue };
        let texture = cache.get(
            &device,
            TextureDescriptor {
                label: Some("gs_frame_copy"),
                size: Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: view.target_format,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            },
        );
        let sampler = device.create_sampler(&SamplerDescriptor { label: Some("gs_frame_copy"), mag_filter: FilterMode::Nearest, min_filter: FilterMode::Nearest, ..default() });
        commands.entity(entity).insert(ViewTransmissionTexture { texture: texture.texture, view: texture.default_view, sampler });
    }
}

/// The phase's items split where a draw reads the frame: each stretch's
/// item range, and whether it starts with a copy.
fn stretches(phase_len: usize, item: impl Fn(usize) -> Option<(bool, usize)>) -> Vec<(Range<usize>, bool)> {
    let mut out: Vec<(Range<usize>, bool)> = Vec::new();
    let mut k = 0;
    while k < phase_len {
        let Some((reads, batch)) = item(k) else { break };
        let next = (k + batch.max(1)).min(phase_len);
        match out.last_mut() {
            Some((range, _)) if !reads => range.end = next,
            _ => out.push((k..next, reads)),
        }
        k = next;
    }
    out
}

/// The draws [`stretches_pass`] made, hidden from Bevy's pass (their
/// batches emptied) and put back after it.
#[derive(Resource, Default)]
struct Hidden(Vec<(RetainedViewEntity, Vec<Range<u32>>)>);

/// The blended phase in stretches, the frame copied before each draw that
/// reads it.
fn stretches_pass(
    world: &World,
    view: ViewQuery<(&ExtractedCamera, &ExtractedView, &ViewTarget, &ViewDepthTexture, Option<&ViewTransmissionTexture>)>,
    phases: Res<ViewSortedRenderPhases<Transparent3d>>,
    readers: Res<Readers>,
    mut ctx: RenderContext,
) {
    let view_entity = view.entity();
    let (camera, extracted, target, depth, copy) = view.into_inner();
    let Some(copy) = copy else { return };
    let Some(phase) = phases.get(&extracted.retained_view_entity) else { return };
    let items: Vec<_> = phase.items.values().map(|item| (readers.0.contains(&item.entity.1), item.batch_range().len())).collect();
    if !reads(&items) {
        return;
    }
    let size = target.main_texture().size();
    let extent = Extent3d { width: size.width.min(copy.texture.width()), height: size.height.min(copy.texture.height()), depth_or_array_layers: 1 };
    for (range, reads) in stretches(items.len(), |k| items.get(k).copied()) {
        if reads {
            ctx.command_encoder().copy_texture_to_texture(target.main_texture().as_image_copy(), copy.texture.as_image_copy(), extent);
        }
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("gs_frame_stretch"),
            color_attachments: &[Some(target.get_color_attachment())],
            depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
            ..default()
        });
        crate::views::set_viewport(&mut pass, Some(camera));
        if let Err(err) = phase.render_range(&mut pass, world, view_entity, range) {
            error!("the blended draws reading the frame: {err:?}");
        }
    }
}

/// Whether a draw of the phase (not emptied) reads the frame.
fn reads(items: &[(bool, usize)]) -> bool {
    items.iter().any(|(reads, n)| *reads && *n > 0)
}

/// The draws [`stretches_pass`] made, hidden from Bevy's pass.
fn hide(view: ViewQuery<(&ExtractedView, Has<ViewTransmissionTexture>)>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>, readers: Res<Readers>, mut hidden: ResMut<Hidden>) {
    let (extracted, copy) = view.into_inner();
    let key = extracted.retained_view_entity;
    let Some(phase) = phases.get_mut(&key) else { return };
    if !copy || !reads(&phase.items.values().map(|item| (readers.0.contains(&item.entity.1), item.batch_range().len())).collect::<Vec<_>>()) {
        return;
    }
    let ranges = phase.items.values_mut().map(|item| std::mem::replace(item.batch_range_mut(), 0..0)).collect();
    hidden.0.push((key, ranges));
}

fn restore(view: ViewQuery<&ExtractedView>, mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>, mut hidden: ResMut<Hidden>) {
    let key = view.into_inner().retained_view_entity;
    let Some(at) = hidden.0.iter().position(|(k, _)| *k == key) else { return };
    let (_, ranges) = hidden.0.swap_remove(at);
    let Some(phase) = phases.get_mut(&key) else { return };
    for (item, range) in phase.items.values_mut().zip(ranges) {
        *item.batch_range_mut() = range;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_at_readers() {
        // Items: plain, plain, reader, plain, reader (batched over 2), plain.
        let items = [(false, 1), (false, 1), (true, 1), (false, 1), (true, 2), (true, 0), (false, 1)];
        let s = stretches(items.len(), |k| items.get(k).copied());
        assert_eq!(s, vec![(0..2, false), (2..4, true), (4..7, true)]);
    }
}
