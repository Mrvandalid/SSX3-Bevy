//! The material parameters that change every frame (a rider's light set,
//! a scrolling texture's offset, a lit instance's set), kept on the GPU
//! without re-preparing the material.
//!
//! Bevy answers a modified material by preparing it again: a new uniform
//! buffer and bind group, and every mesh drawing it re-specialised and
//! re-extracted. The riders' sets and the scrolling offsets change each
//! frame (about 130 materials on Snow Jam), so that was every frame. A
//! material edited through [`Dynamic::edit`] gets a slot instead (once,
//! with one ordinary modification to tell its shader the slot): the edit
//! goes to the asset untracked, so everything reading the asset (copies
//! cloned from it, `crate::render::gs_layer7`) still sees the values as they are,
//! and the slot's values go to a storage buffer the material binds
//! ([`DynamicMaterial::BUFFER`]), written in place each frame. The shaders
//! read a slotted material's values from there (`gs_model.wgsl`,
//! `gs_rider.wgsl`), the same values the uniform would hold, at the same
//! frame.
//!
//! A copy of a slotted material (an asset added with another's slot) loses
//! the slot and draws from its own uniform, as any other material; a
//! material modified the ordinary way has its slot's values taken again
//! from the asset.

use std::marker::PhantomData;
use std::ops::Range;

use bevy::asset::RenderAssetUsages;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::RenderQueue;
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};

/// A material with values kept in a slot.
pub trait DynamicMaterial: Asset + Clone {
    /// The storage buffer its slots live in (a fixed handle, so that the
    /// material can name it from its constructor).
    const BUFFER: Handle<ShaderBuffer>;
    /// A slot's size in floats (the shader's struct's stride / 4).
    const FLOATS: usize;
    /// The slots there are (slot 0 is none).
    const SLOTS: u32;
    /// Its slot, 0 for none.
    fn slot(&self) -> u32;
    fn set_slot(&mut self, slot: u32);
    /// Its slot's values, [`Self::FLOATS`] of them.
    fn values(&self, out: &mut Vec<f32>);
}

pub const MODEL_SLOTS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("5a1f3c64-3e3b-4c1e-9a52-7d0c8e2b6f41");
pub const RIDER_SLOTS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("0d6e2b7a-91c4-4f58-8e3d-2a6b5c9f1e07");

/// `gs_model.wgsl`'s `ModelSlot`: the texture's offset (xy), the light set.
impl DynamicMaterial for crate::render::gs::ModelMaterial {
    const BUFFER: Handle<ShaderBuffer> = MODEL_SLOTS;
    const FLOATS: usize = 4 + 40;
    const SLOTS: u32 = 4096;
    fn slot(&self) -> u32 {
        self.params.dynamic.x
    }
    fn set_slot(&mut self, slot: u32) {
        self.params.dynamic.x = slot;
    }
    fn values(&self, out: &mut Vec<f32>) {
        out.extend([self.params.uv_offset.x, self.params.uv_offset.y, 0.0, 0.0]);
        out.extend(self.params.light.iter().flat_map(|c| c.to_array()));
    }
}

/// `gs_rider.wgsl`'s `RiderSlot`: the light set.
impl DynamicMaterial for crate::render::gs::RiderMaterial {
    const BUFFER: Handle<ShaderBuffer> = RIDER_SLOTS;
    const FLOATS: usize = 40;
    const SLOTS: u32 = 1024;
    fn slot(&self) -> u32 {
        self.params.slot
    }
    fn set_slot(&mut self, slot: u32) {
        self.params.slot = slot;
    }
    fn values(&self, out: &mut Vec<f32>) {
        out.extend(self.params.light.iter().flat_map(|c| c.to_array()));
    }
}

/// The slots of materials of type `M` (main world).
#[derive(Resource)]
pub struct Dynamic<M: DynamicMaterial> {
    slots: HashMap<AssetId<M>, u32>,
    free: Vec<u32>,
    next: u32,
    /// Slotted materials whose values changed this frame.
    dirty: HashSet<AssetId<M>>,
}

impl<M: DynamicMaterial> Default for Dynamic<M> {
    fn default() -> Self {
        Dynamic { slots: HashMap::default(), free: Vec::new(), next: 1, dirty: HashSet::default() }
    }
}

impl<M: DynamicMaterial> Dynamic<M> {
    /// Applies `f` to material `id`, as `materials.get_mut(id)` and `f`
    /// would, without preparing the material again (but the first time).
    pub fn edit(&mut self, materials: &mut Assets<M>, id: impl Into<AssetId<M>>, f: impl FnOnce(&mut M)) {
        let id = id.into();
        let Some(mut asset) = materials.get_mut(id) else { return };
        let m = asset.bypass_change_detection();
        f(m);
        if m.slot() != 0 && self.slots.get(&id) == Some(&m.slot()) {
            self.dirty.insert(id);
            return;
        }
        // Not slotted yet: a slot, and the material prepared again once to
        // read it (or, with none left, prepared again as it always was).
        let slot = self.free.pop().or_else(|| (self.next < M::SLOTS).then(|| {
            self.next += 1;
            self.next - 1
        }));
        if let Some(slot) = slot {
            self.slots.insert(id, slot);
            self.dirty.insert(id);
            m.set_slot(slot);
        }
        asset.into_inner();
    }
}

/// This frame's slot values to upload (main world, read by the extraction).
#[derive(Resource)]
struct Pending<M: DynamicMaterial> {
    writes: Vec<(u32, Vec<f32>)>,
    _m: PhantomData<M>,
}

impl<M: DynamicMaterial> Default for Pending<M> {
    fn default() -> Self {
        Pending { writes: Vec::new(), _m: PhantomData }
    }
}

/// The slots' values as uploaded, and the range changed since (render
/// world).
#[derive(Resource)]
struct Mirror<M: DynamicMaterial> {
    floats: Vec<f32>,
    dirty: Option<Range<usize>>,
    _m: PhantomData<M>,
}

impl<M: DynamicMaterial> Default for Mirror<M> {
    fn default() -> Self {
        Mirror { floats: vec![0.0; M::SLOTS as usize * M::FLOATS], dirty: None, _m: PhantomData }
    }
}

pub struct DynamicPlugin<M>(PhantomData<M>);

impl<M> Default for DynamicPlugin<M> {
    fn default() -> Self {
        DynamicPlugin(PhantomData)
    }
}

impl<M: DynamicMaterial> Plugin for DynamicPlugin<M> {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dynamic<M>>()
            .init_resource::<Pending<M>>()
            .add_systems(Startup, add_buffer::<M>)
            .add_systems(PostUpdate, follow_events::<M>.after(bevy::asset::AssetEventSystems))
            .add_systems(Last, gather::<M>);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.init_resource::<Mirror<M>>().add_systems(ExtractSchedule, extract::<M>).add_systems(Render, upload::<M>.in_set(RenderSystems::PrepareResources));
        }
    }
}

fn add_buffer<M: DynamicMaterial>(mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let size = M::SLOTS as usize * M::FLOATS * 4;
    let _ = buffers.insert(M::BUFFER.id(), ShaderBuffer::with_size(size, RenderAssetUsages::RENDER_WORLD));
}

/// Copies lose their source's slot; removed materials free theirs; a
/// material modified the ordinary way has its slot's values taken again.
fn follow_events<M: DynamicMaterial>(mut events: MessageReader<AssetEvent<M>>, mut dynamic: ResMut<Dynamic<M>>, mut materials: ResMut<Assets<M>>) {
    for e in events.read() {
        match *e {
            AssetEvent::Added { id } => {
                if let Some(m) = materials.get_mut_untracked(id)
                    && m.slot() != 0
                    && dynamic.slots.get(&id) != Some(&m.slot())
                {
                    m.set_slot(0);
                }
            }
            AssetEvent::Modified { id } => {
                if dynamic.slots.contains_key(&id) {
                    dynamic.dirty.insert(id);
                }
            }
            AssetEvent::Removed { id } => {
                if let Some(slot) = dynamic.slots.remove(&id) {
                    dynamic.free.push(slot);
                    dynamic.dirty.remove(&id);
                }
            }
            _ => {}
        }
    }
}

/// The changed slots' values, for this frame's extraction.
fn gather<M: DynamicMaterial>(mut dynamic: ResMut<Dynamic<M>>, mut pending: ResMut<Pending<M>>, materials: Res<Assets<M>>) {
    pending.writes.clear();
    let dynamic = &mut *dynamic;
    for id in dynamic.dirty.drain() {
        let (Some(&slot), Some(m)) = (dynamic.slots.get(&id), materials.get(id)) else { continue };
        let mut values = Vec::with_capacity(M::FLOATS);
        m.values(&mut values);
        debug_assert_eq!(values.len(), M::FLOATS);
        pending.writes.push((slot, values));
    }
}

fn extract<M: DynamicMaterial>(pending: Extract<Res<Pending<M>>>, mut mirror: ResMut<Mirror<M>>) {
    for (slot, values) in &pending.writes {
        let at = *slot as usize * M::FLOATS;
        let range = at..at + values.len();
        mirror.floats[range.clone()].copy_from_slice(values);
        mirror.dirty = Some(match mirror.dirty.take() {
            Some(d) => d.start.min(range.start)..d.end.max(range.end),
            None => range,
        });
    }
}

/// The changed range into the buffer, once it's on the GPU (kept until then).
fn upload<M: DynamicMaterial>(mut mirror: ResMut<Mirror<M>>, buffers: Res<RenderAssets<GpuShaderBuffer>>, queue: Res<RenderQueue>) {
    let Some(range) = mirror.dirty.clone() else { return };
    let Some(buffer) = buffers.get(M::BUFFER.id()) else { return };
    let bytes: Vec<u8> = mirror.floats[range.clone()].iter().flat_map(|f| f.to_le_bytes()).collect();
    queue.write_buffer(&buffer.buffer, range.start as u64 * 4, &bytes);
    mirror.dirty = None;
}
