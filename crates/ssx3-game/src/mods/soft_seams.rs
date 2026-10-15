//! The `soft-seams` mod (`docs/mods.md`): where two terrain patches with
//! different textures meet, each fades into the other's texture over a band
//! along the edge (and into the diagonal neighbour's at a corner), so the
//! seam is a gradient instead of a hard line. The neighbours and the weights
//! are `ssx3_mods::soft_seams`'s; this is the GPU's side.
//!
//! **The seam** is in the terrain's fragment shaders (`gs_terrain.wgsl`,
//! `gs_terrain_shadow.wgsl`, through `soft_seams.wgsl`): the texel, sampled
//! as the game samples it, goes through `soft_seams`, which returns it as it
//! is while the table's first word is 0. Every terrain material binds the
//! table ([`Seams::buffer`], 16 bytes of zeros until the mod is first on)
//! and the arrays (none until then: the fallback image, never read).
//!
//! **No new vertex data:** the fragment's (u, v) on its patch comes from the
//! lightmap coordinates the vertices already carry (`Patch::lightmap_uv` is
//! `(x + v·w, y + u·h)` over the patch's lightmap rectangle, which the
//! table holds), and the patch from the index the terrain's vertices carry
//! for the hidden test ([`crate::render::gs::ATTRIBUTE_PATCH`]), so the game's grids
//! and the `fine-terrain` mod's are both covered as they are. The riders'
//! shadow overlays (`crate::render::shadow`) redraw patches and blend the same way;
//! their meshes carry the patch index only with the mod on.
//!
//! **The textures** a patch may fade toward (`soft_seams::wanted`: 268 on
//! the disc's world) sit in texture arrays, one per size (32², 64², 128 × 64
//! and 128²; four bindings), each at its own size with its own levels
//! (decoded from the world's blocks as the base textures are), so the
//! neighbour is sampled at the GS's level from its own K, as the base
//! texture is: no material or draw call is added. A size past the fourth
//! gets no layer (none on the disc). A marked texture (snow with
//! markings, `soft_seams::Look::Marked`: 55 on the disc's world) gets a
//! second layer beside its own, its cleaned copy (`soft_seams::inpaint`, its
//! levels made by halving), which `marked` cleaned fades in in its place.
//!
//! **With `hd-textures`:** when that mod puts an image in place (or back)
//! under a texture's handle, the image is resampled to the layer's size and
//! written over the layer on the GPU (in place, so no material is rebound):
//! the fade shows the HD image's colours at the PS2 texture's resolution.

use std::collections::{BTreeMap, HashMap};

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};
use bevy::render::renderer::RenderQueue;
use bevy::render::storage::ShaderBuffer;
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use ssx3_formats::world::patch::Patch;
use ssx3_formats::world::texture;
use ssx3_mods::Mod;
use ssx3_mods::soft_seams::{self, Around, SoftSeams};

use crate::render::gs::{TerrainMaterial, TerrainShadowMaterial};

/// Registers `soft_seams.wgsl`, the shader library the terrain's fragment
/// shaders import (called by `GsPlugin`, where they are registered).
pub fn load_shader(app: &mut App) {
    bevy::shader::load_shader_library!(app, "soft_seams.wgsl");
}

pub struct SoftSeamsPlugin;

impl Plugin for SoftSeamsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SeamWrites>().add_systems(Update, sync).add_systems(PreUpdate, follow_hd.after(crate::mods::hd::HdSet));
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.init_resource::<PendingWrites>().add_systems(ExtractSchedule, extract_writes).add_systems(Render, apply_writes.in_set(RenderSystems::PrepareResources));
        }
    }
}

/// The arrays' bindings, one size each.
const ARRAYS: usize = 4;

/// The mod's state for a race: the table every terrain material binds, and
/// what was built when the mod was first on.
#[derive(Resource)]
pub(crate) struct Seams {
    pub buffer: Handle<ShaderBuffer>,
    built: Option<Built>,
    /// The settings and whether on, as last written to the table.
    applied: Option<(SoftSeams, bool)>,
}

struct Built {
    around: Vec<Around>,
    arrays: [Option<Handle<Image>>; ARRAYS],
    layers: HashMap<i16, Layer>,
    /// The marked textures' cleaned copies.
    cleaned: HashMap<i16, Layer>,
    /// Each array's texel size and levels.
    sizes: [(u32, u32, u32); ARRAYS],
    /// The textures' images, for `hd-textures`' swaps ([`follow_hd`]).
    handles: HashMap<AssetId<Image>, i16>,
}

/// A texture's place among the arrays.
#[derive(Clone, Copy)]
struct Layer {
    /// Its number in the table's layer list.
    id: u16,
    array: u32,
    index: u32,
    /// Its own levels (the GS's level is held to them) and K / 16.
    levels: u32,
    k: f32,
    look: soft_seams::Look,
    /// Its marks' spread (`soft_seams::mark_spread`).
    spread: u8,
}

impl Seams {
    /// Before the mod is on: an empty table.
    pub fn new(buffers: &mut Assets<ShaderBuffer>) -> Self {
        Seams { buffer: buffers.add(ShaderBuffer::new(&[0_u8; 16], RenderAssetUsages::default())), built: None, applied: None }
    }

    /// The arrays the materials bind (none before the mod is first on).
    pub fn arrays(&self) -> [Option<Handle<Image>>; ARRAYS] {
        self.built.as_ref().map_or_else(Default::default, |b| b.arrays.clone())
    }

    /// Whether the table is on: the shadow overlays then carry the patch index.
    pub fn on(&self) -> bool {
        self.applied.is_some_and(|(_, on)| on) && self.built.is_some()
    }
}

impl soft_seams::Looks for Built {
    fn layer(&self, t: i16) -> Option<u16> {
        self.layers.get(&t).map(|l| l.id)
    }
    fn look(&self, t: i16) -> soft_seams::Look {
        self.layers.get(&t).map_or(soft_seams::Look::Other, |l| l.look)
    }
    fn cleaned(&self, t: i16) -> Option<u16> {
        self.cleaned.get(&t).map(|l| l.id)
    }
    fn mark_spread(&self, t: i16) -> u8 {
        self.layers.get(&t).map_or(40, |l| l.spread)
    }
}

/// A material's `seam_*` fields set to `arrays`.
pub(crate) trait SeamBindings {
    fn set_arrays(&mut self, arrays: [Option<Handle<Image>>; ARRAYS]);
}

impl SeamBindings for TerrainMaterial {
    fn set_arrays(&mut self, [a, b, c, d]: [Option<Handle<Image>>; ARRAYS]) {
        (self.seam_0, self.seam_1, self.seam_2, self.seam_3) = (a, b, c, d);
    }
}

impl SeamBindings for TerrainShadowMaterial {
    fn set_arrays(&mut self, [a, b, c, d]: [Option<Handle<Image>>; ARRAYS]) {
        (self.seam_0, self.seam_1, self.seam_2, self.seam_3) = (a, b, c, d);
    }
}

/// Builds what the mod needs when it is first on in a race, and writes the
/// table again whenever the mod or its options change (same size: written
/// in place, no material touched).
#[allow(clippy::too_many_arguments)]
fn sync(
    args: Res<crate::Args>,
    seams: Option<ResMut<Seams>>,
    terrain: Option<Res<crate::fx::trail::Terrain>>,
    looks: Option<Res<crate::world::TerrainLooks>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    mut shadows: ResMut<Assets<TerrainShadowMaterial>>,
) {
    let (Some(mut seams), Some(terrain), Some(looks)) = (seams, terrain, looks) else { return };
    let on = crate::mods::on(&args, Mod::SoftSeams);
    let settings = SoftSeams::of(&args.mod_options);
    if seams.applied == Some((settings, on)) || (!on && seams.built.is_none()) {
        return;
    }
    let patches: Vec<&Patch> = terrain.0.patches().collect();
    if seams.built.is_none() {
        let started = std::time::Instant::now();
        let built = build(&patches, &terrain.0, &looks, &mut images);
        for (_, m) in materials.iter_mut() {
            m.set_arrays(built.arrays.clone());
        }
        for (_, m) in shadows.iter_mut() {
            m.set_arrays(built.arrays.clone());
        }
        info!("soft-seams: {} layers ({} cleaned) in {:?}, {:.1} ms", built.layers.len() + built.cleaned.len(), built.cleaned.len(), built.sizes, started.elapsed().as_secs_f64() * 1000.0);
        seams.built = Some(built);
    }
    let Some(built) = seams.built.as_ref() else { return };
    let mut words = soft_seams::table(&patches, &built.around, built, settings, on);
    let mut layers: Vec<&Layer> = built.layers.values().chain(built.cleaned.values()).collect();
    layers.sort_by_key(|l| l.id);
    for l in layers {
        words.extend([l.k.to_bits(), l.array | l.levels << 4 | l.index << 8 | u32::from(l.spread) << 24]);
    }
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let same_size = buffers.get(&seams.buffer).and_then(|b| b.data.as_ref()).is_some_and(|d| d.len() == bytes.len());
    if same_size {
        if let Some(mut b) = buffers.get_mut(&seams.buffer) {
            b.data = Some(bytes);
        }
    } else {
        // The first table: a new buffer, so every material is bound again.
        let _ = buffers.insert(&seams.buffer, ShaderBuffer::new(&bytes, RenderAssetUsages::default()));
        for (_, m) in materials.iter_mut() {
            m.seams = seams.buffer.clone();
        }
        for (_, m) in shadows.iter_mut() {
            m.seams = seams.buffer.clone();
        }
    }
    seams.applied = Some((settings, on));
}

/// The arrays and layers: every texture a patch may fade toward, decoded
/// from the world's blocks, by size.
fn build(patches: &[&Patch], ground: &ssx3_fx::ground::Ground, looks: &crate::world::TerrainLooks, images: &mut Assets<Image>) -> Built {
    let around = Around::find(patches);
    let mut decoded: Vec<(i16, texture::Texture)> = Vec::new();
    for id in soft_seams::wanted(patches, &around) {
        if let Some(t) = ground.texture_block(id as u32).and_then(|b| texture::decode_raw(b).ok()) {
            decoded.push((id, t));
        }
    }
    // The sizes, the most used first.
    let mut counts: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (_, t) in &decoded {
        *counts.entry((t.width, t.height)).or_default() += 1;
    }
    let mut by_count: Vec<((u32, u32), usize)> = counts.into_iter().collect();
    by_count.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
    let sizes: Vec<(u32, u32)> = by_count.iter().take(ARRAYS).map(|&(s, _)| s).collect();
    let mut arrays: [Option<Handle<Image>>; ARRAYS] = Default::default();
    let mut array_sizes = [(1, 1, 1); ARRAYS];
    let mut layers = HashMap::new();
    let mut cleaned = HashMap::new();
    for (a, &(w, h)) in sizes.iter().enumerate() {
        let members: Vec<&(i16, texture::Texture)> = decoded.iter().filter(|(_, t)| (t.width, t.height) == (w, h)).collect();
        let levels = members.iter().map(|(_, t)| 1 + t.mips.len() as u32).max().unwrap_or(1);
        let mut data = Vec::new();
        let mut index = 0;
        for (id, t) in &members {
            let look = soft_seams::look(&t.rgba);
            let mut level = t.rgba.clone();
            for l in 0..levels {
                if l > 0 {
                    level = t.mips.get(l as usize - 1).cloned().unwrap_or_else(|| halve(&level, (w >> (l - 1)).max(1), (h >> (l - 1)).max(1)));
                }
                data.extend_from_slice(&level);
            }
            let layer = Layer { id: (layers.len() + cleaned.len()) as u16, array: a as u32, index, levels: 1 + t.mips.len() as u32, k: crate::render::gs::mip_k(t.mip_k), look, spread: soft_seams::mark_spread(&t.rgba) };
            layers.insert(*id, layer);
            index += 1;
            if look == soft_seams::Look::Marked {
                data.extend(cleaned_levels(&t.rgba, w, h, levels));
                cleaned.insert(*id, Layer { id: (layers.len() + cleaned.len()) as u16, index, ..layer });
                index += 1;
            }
        }
        let mut image = Image::new_uninit(Extent3d { width: w, height: h, depth_or_array_layers: index }, TextureDimension::D2, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
        image.texture_descriptor.mip_level_count = levels;
        image.data = Some(data);
        image.sampler = ImageSampler::Default;
        // A 2D array whatever its layer count (one layer would make a 2D view).
        image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
        arrays[a] = Some(images.add(image));
        array_sizes[a] = (w, h, levels);
    }
    let handles = looks.groups.iter().filter(|(k, _)| layers.contains_key(&k.0)).map(|(k, g)| (g.0.id(), k.0)).collect();
    Built { around, arrays, layers, cleaned, sizes: array_sizes, handles }
}

/// A marked texture's cleaned copy (`soft_seams::inpaint`) from its first
/// level `rgba` (`w` × `h`), with `levels` levels, each the last halved.
fn cleaned_levels(rgba: &[u8], w: u32, h: u32, levels: u32) -> Vec<u8> {
    let mut level = soft_seams::inpaint(rgba, w, h);
    let mut out = Vec::new();
    for l in 0..levels {
        if l > 0 {
            level = halve(&level, (w >> (l - 1)).max(1), (h >> (l - 1)).max(1));
        }
        out.extend_from_slice(&level);
    }
    out
}

/// An RGBA image `w` × `h` halved (each side at least 1), by the mean of
/// each 2 × 2 (or 2 × 1) block.
fn halve(src: &[u8], w: u32, h: u32) -> Vec<u8> {
    resample(src, w, h, (w / 2).max(1), (h / 2).max(1))
}

/// An RGBA image `sw` × `sh` brought to `dw` × `dh` (not larger) by the mean
/// of the texels each target texel covers.
fn resample(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((dw * dh * 4) as usize);
    for y in 0..dh {
        let (y0, y1) = (y * sh / dh, ((y + 1) * sh / dh).max(y * sh / dh + 1));
        for x in 0..dw {
            let (x0, x1) = (x * sw / dw, ((x + 1) * sw / dw).max(x * sw / dw + 1));
            let mut sum = [0_u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let at = ((sy * sw + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(src[at + c]);
                    }
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}

/// Layer writes waiting for the render world: the array, the layer, the
/// level, its size and its texels.
#[derive(Resource, Default)]
struct SeamWrites(Vec<SeamWrite>);

struct SeamWrite {
    image: AssetId<Image>,
    layer: u32,
    level: u32,
    width: u32,
    height: u32,
    data: Vec<u8>,
}

/// When `hd-textures` puts an image in place or back under a texture with
/// a layer, the layer is made again from it at the layer's size and levels
/// (an uncompressed image only: a block-compressed one keeps the layer as
/// it was).
fn follow_hd(seams: Option<Res<Seams>>, touched: Res<crate::mods::hd::Touched>, images: Res<Assets<Image>>, mut writes: ResMut<SeamWrites>) {
    let Some(built) = seams.as_ref().and_then(|s| s.built.as_ref()) else { return };
    if !touched.is_changed() {
        return;
    }
    let before = writes.0.len();
    let mut layers = 0;
    for id in touched.swapped() {
        let Some(layer) = built.handles.get(&id).and_then(|t| built.layers.get(t)) else { continue };
        let (Some(image), Some(array)) = (images.get(id), built.arrays[layer.array as usize].as_ref()) else { continue };
        let Some(data) = image.data.as_ref().filter(|_| image.texture_descriptor.format == TextureFormat::Rgba8Unorm) else { continue };
        let (sw, sh) = (image.width(), image.height());
        // Each of the image's levels: its size and where its texels start.
        let mut src = Vec::new();
        let mut at = 0;
        for l in 0..image.texture_descriptor.mip_level_count.max(1) {
            let (w, h) = ((sw >> l).max(1), (sh >> l).max(1));
            let len = (w * h * 4) as usize;
            if at + len > data.len() {
                break;
            }
            src.push((w, h, &data[at..at + len]));
            at += len;
        }
        let (w, h, levels) = built.sizes[layer.array as usize];
        let mut first = None;
        for l in 0..levels {
            let (tw, th) = ((w >> l).max(1), (h >> l).max(1));
            // The smallest of the image's levels at least the target's size.
            let Some(&(lw, lh, texels)) = src.iter().rev().find(|(lw, lh, _)| *lw >= tw && *lh >= th).or(src.first()) else { break };
            let data = if (lw, lh) == (tw, th) { texels.to_vec() } else { resample(texels, lw, lh, tw.min(lw), th.min(lh)) };
            if data.len() != (tw * th * 4) as usize {
                break;
            }
            if l == 0 {
                first = Some(data.clone());
            }
            writes.0.push(SeamWrite { image: array.id(), layer: layer.index, level: l, width: tw, height: th, data });
        }
        // A marked texture's cleaned copy, made again from the image.
        if let (Some(c), Some(first)) = (built.handles.get(&id).and_then(|t| built.cleaned.get(t)), first) {
            let data = cleaned_levels(&first, w, h, levels);
            let mut at = 0;
            for l in 0..levels {
                let (tw, th) = ((w >> l).max(1), (h >> l).max(1));
                let len = (tw * th * 4) as usize;
                writes.0.push(SeamWrite { image: array.id(), layer: c.index, level: l, width: tw, height: th, data: data[at..at + len].to_vec() });
                at += len;
            }
        }
        layers += 1;
    }
    if layers > 0 && crate::mods::hd::log_on() {
        info!("soft-seams: {layers} layers made again from the images put in place ({} writes)", writes.0.len() - before);
    }
}

/// The render world's writes, each with the frames it has waited for its
/// array.
#[derive(Resource, Default)]
struct PendingWrites(Vec<(SeamWrite, u32)>);

fn extract_writes(mut main: ResMut<MainWorld>, mut pending: ResMut<PendingWrites>) {
    if let Some(mut writes) = main.get_resource_mut::<SeamWrites>()
        && !writes.0.is_empty()
    {
        pending.0.extend(writes.0.drain(..).map(|w| (w, 0)));
    }
}

/// Writes the layers into the arrays' textures in place; a write whose array
/// isn't on the GPU yet waits (two seconds at most: then its race is gone).
fn apply_writes(gpu: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>, mut pending: ResMut<PendingWrites>) {
    pending.0.retain_mut(|(w, age)| {
        let Some(g) = gpu.get(w.image) else {
            *age += 1;
            return *age < 120;
        };
        queue.write_texture(
            TexelCopyTextureInfo { texture: &g.texture, mip_level: w.level, origin: Origin3d { x: 0, y: 0, z: w.layer }, aspect: TextureAspect::All },
            &w.data,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w.width * 4), rows_per_image: Some(w.height) },
            Extent3d { width: w.width, height: w.height, depth_or_array_layers: 1 },
        );
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader steps through the table by the patch's words.
    #[test]
    fn the_shader_knows_the_table() {
        assert!(include_str!("soft_seams.wgsl").contains(&format!("{}u * patch_id", soft_seams::WORDS)));
        assert!(include_str!("soft_seams.wgsl").contains(&format!("let r = {}u", soft_seams::HEADER)));
    }

    #[test]
    fn resampling_averages() {
        // 2 × 2 to 1 × 1: the mean, rounded.
        let src = [0, 0, 0, 0, 10, 20, 30, 40, 0, 0, 0, 0, 11, 21, 31, 41];
        assert_eq!(resample(&src, 2, 2, 1, 1), vec![5, 10, 15, 20]);
        // 3 × 1 to 2 × 1: texels 0 and 1..2.
        let src = [30, 0, 0, 0, 10, 0, 0, 0, 20, 0, 0, 0];
        assert_eq!(resample(&src, 3, 1, 2, 1), vec![30, 0, 0, 0, 15, 0, 0, 0]);
        assert_eq!(halve(&[7, 7, 7, 7], 1, 1), vec![7, 7, 7, 7]);
    }
}
