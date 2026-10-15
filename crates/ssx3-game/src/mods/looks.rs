//! The presentation mods that change how the GS shaders take a texel
//! (`docs/mods.md`): `sharp-textures` (the level from the coordinates'
//! screen-space rates, anisotropic, instead of the GS's by depth) and
//! `smooth-lightmaps` (the terrain's lightmaps bicubic instead of bilinear).
//! The shaders' side is `looks.wgsl` and `looks_bindings.wgsl`.
//!
//! What the materials bind (terrain, its shadows' redraw, models, riders;
//! `gs.rs`), the same for all of them, so switching a mod or an option
//! touches no material:
//! - [`LOOKS`]: eight words, the header (`ssx3_mods::sharp_textures::header`)
//!   then `clean-edges`' switch ([`Looks::edges`]) and three unused, all
//!   zero with the mods off, written in place when they change;
//! - [`SHARP_SAMPLER`]: a 1 × 1 image whose sampler is linear within and
//!   across levels, repeating, with 16× anisotropy; the shaders use it only
//!   with `sharp-textures` on;
//! - [`LIGHTMAP_RECTS`] (the terrain's): each patch's lightmap rectangle,
//!   built the first time `smooth-lightmaps` is on in a race (until then
//!   16 bytes of zeros), when the terrain's materials are bound again once.
//!
//! The flag-8 models' pass (`gs_layer7.rs`) reads [`Looks`] in the render
//! world and the sampler's [`SHARP_SAMPLER`] image.
//!
//! With both mods off the shaders take the GS's path as before: the header
//! is zero, so nothing else is read.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use ssx3_mods::{sharp_textures, smooth_lightmaps, Mod};

use crate::render::gs::{TerrainMaterial, TerrainShadowMaterial};

pub const LOOKS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("3c9e51d2-7a4b-4f06-b8e1-5d2a9c7f0e13");
pub const LIGHTMAP_RECTS: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("b8f2a614-0c3d-4e97-a51b-6e9d2c4f8a70");
pub const SHARP_SAMPLER: Handle<Image> = bevy::asset::uuid_handle!("e17d4b90-25a8-4c3f-9d6e-0b7a1f5c3e28");

pub struct LooksPlugin;

impl Plugin for LooksPlugin {
    fn build(&self, app: &mut App) {
        bevy::shader::load_shader_library!(app, "looks.wgsl");
        bevy::shader::load_shader_library!(app, "looks_bindings.wgsl");
        app.init_resource::<Looks>().add_plugins(ExtractResourcePlugin::<Looks>::default()).add_systems(Startup, add_assets).add_systems(Update, sync);
    }
}

/// The header as last written ([`LOOKS`]), for the flag-8 models' pass.
#[derive(Resource, Clone, Copy, Default, PartialEq, ExtractResource)]
pub struct Looks {
    pub header: [u32; 4],
    /// `clean-edges`: 1 on (the GS shaders' alpha test made per sample).
    pub edges: u32,
}

impl Looks {
    /// `sharp-textures`' (on, anisotropy, bias), as `gs_layer7.wgsl`'s view
    /// holds them; zeros with it off.
    pub fn sharp(&self) -> [f32; 3] {
        if self.header[0] == 0 {
            return [0.0; 3];
        }
        [1.0, f32::from_bits(self.header[1]), f32::from_bits(self.header[2])]
    }
}

fn add_assets(mut buffers: ResMut<Assets<ShaderBuffer>>, mut images: ResMut<Assets<Image>>) {
    let _ = buffers.insert(LOOKS.id(), ShaderBuffer::new(&[0_u8; 32], RenderAssetUsages::default()));
    let _ = buffers.insert(LIGHTMAP_RECTS.id(), ShaderBuffer::new(&[0_u8; 16], RenderAssetUsages::default()));
    let _ = images.insert(SHARP_SAMPLER.id(), sharp_image());
}

/// The sampler's image: one texel, never read.
fn sharp_image() -> Image {
    let mut image = Image::new(Extent3d { width: 1, height: 1, depth_or_array_layers: 1 }, TextureDimension::D2, vec![0; 4], TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    let mut s = ImageSamplerDescriptor::linear();
    s.set_address_mode(ImageAddressMode::Repeat);
    s.mipmap_filter = ImageFilterMode::Linear;
    s.set_anisotropic_filter(16);
    image.sampler = ImageSampler::Descriptor(s);
    image
}

/// The header from the run's mods and options, and the patches' rectangles
/// once `smooth-lightmaps` is on with a terrain.
#[allow(clippy::too_many_arguments)]
fn sync(
    args: Res<crate::Args>,
    terrain: Option<Res<crate::fx::trail::Terrain>>,
    mut looks: ResMut<Looks>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut shadows: ResMut<Assets<TerrainShadowMaterial>>,
    race_epoch: Res<crate::mode::RaceEpoch>,
    mut rects_built: Local<Option<(u32, usize)>>,
) {
    let smooth = crate::mods::on(&args, Mod::SmoothLightmaps);
    if let Some(terrain) = terrain.as_ref().filter(|_| smooth) {
        // The terrain is written every frame (`trail::ground_colours`), so
        // its change ticks say nothing: a race and a patch count are a world.
        let this = (race_epoch.0, terrain.0.patches().count());
        if *rects_built != Some(this) {
            let words = smooth_lightmaps::rects(terrain.0.patches());
            let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            let _ = buffers.insert(LIGHTMAP_RECTS.id(), ShaderBuffer::new(&bytes, RenderAssetUsages::default()));
            // A buffer of a new size: every terrain material bound again.
            for (_, m) in terrains.iter_mut() {
                m.lightmap_rects = LIGHTMAP_RECTS;
            }
            for (_, m) in shadows.iter_mut() {
                m.lightmap_rects = LIGHTMAP_RECTS;
            }
            *rects_built = Some(this);
        }
    }
    let sharp = crate::mods::on(&args, Mod::SharpTextures).then(|| sharp_textures::SharpTextures::of(&args.mod_options));
    let filter = if smooth { smooth_lightmaps::filter(&args.mod_options) } else { 0 };
    let header = sharp_textures::header(sharp, filter);
    let edges = u32::from(crate::mods::on(&args, Mod::CleanEdges));
    if header == looks.header && edges == looks.edges {
        return;
    }
    if let Some(mut b) = buffers.get_mut(LOOKS.id()) {
        b.data = Some(header.iter().chain(&[edges, 0, 0, 0]).flat_map(|w| w.to_le_bytes()).collect());
        looks.header = header;
        looks.edges = edges;
    }
}
