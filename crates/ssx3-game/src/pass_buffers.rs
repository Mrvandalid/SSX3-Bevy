//! The port's own passes' buffers, kept from frame to frame (render world).
//!
//! Each pass sends its view uniform and its vertices every frame; made new
//! each time (a buffer, and a bind group for the uniform), they cost the
//! render thread their creation and the queue their tracking. Kept per
//! view and use, their contents are written in place instead
//! (`queue.write_buffer`, before the frame's commands run, as a new
//! buffer's contents were), and a bind group over a kept buffer is kept
//! with it. A buffer a frame didn't use is let go after it.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{BindGroup, Buffer, BufferDescriptor, BufferId, BufferUsages};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{Render, RenderApp, RenderSystems};

/// Whose a buffer is: the view (and a number telling apart a pass's
/// instances on one view), and the pass's name for it.
pub type At = (Entity, u32);
type Key = (At, &'static str);

#[derive(Resource, Default)]
pub struct PassBuffers {
    buffers: HashMap<Key, (Buffer, bool)>,
    groups: HashMap<Key, (BufferId, BindGroup)>,
}

impl PassBuffers {
    /// Buffer `label` of `at` holding `data`: its size exactly with
    /// `exact` (a uniform, or a storage array whose length the shader
    /// reads), else at least.
    #[allow(clippy::too_many_arguments)]
    pub fn write(&mut self, device: &RenderDevice, queue: &RenderQueue, at: At, label: &'static str, usage: BufferUsages, data: &[u8], exact: bool) -> Buffer {
        let size = (data.len() as u64).max(4);
        let fits = |b: &Buffer| if exact { b.size() == size } else { b.size() >= size };
        let entry = self.buffers.entry((at, label));
        let buffer = match entry {
            bevy::platform::collections::hash_map::Entry::Occupied(mut o) if fits(&o.get().0) => {
                o.get_mut().1 = true;
                o.get().0.clone()
            }
            e => {
                let capacity = if exact { size } else { size.next_power_of_two().max(256) };
                let buffer = device.create_buffer(&BufferDescriptor { label: Some(label), size: capacity, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false });
                e.insert((buffer.clone(), true));
                buffer
            }
        };
        if !data.is_empty() {
            queue.write_buffer(&buffer, 0, data);
        }
        buffer
    }

    /// The bind group `label` of `at` over `buffer`, made by `make`
    /// when `buffer` is new.
    pub fn group(&mut self, at: At, label: &'static str, buffer: &Buffer, make: impl FnOnce() -> BindGroup) -> BindGroup {
        if let Some((id, group)) = self.groups.get(&(at, label))
            && *id == buffer.id()
        {
            return group.clone();
        }
        let group = make();
        self.groups.insert((at, label), (buffer.id(), group.clone()));
        group
    }
}

/// The buffers this frame didn't use let go, with their groups.
fn sweep(mut buffers: ResMut<PassBuffers>) {
    let PassBuffers { buffers, groups } = &mut *buffers;
    buffers.retain(|_, (_, used)| std::mem::take(used));
    let live: bevy::platform::collections::HashSet<BufferId> = buffers.values().map(|(b, _)| b.id()).collect();
    groups.retain(|_, (id, _)| live.contains(id));
}

pub struct PassBuffersPlugin;

impl Plugin for PassBuffersPlugin {
    fn build(&self, app: &mut App) {
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.init_resource::<PassBuffers>().add_systems(Render, sweep.in_set(RenderSystems::Cleanup));
        }
    }
}
