//! The world's surfaces drawn with the GS's arithmetic (`docs/code/render.md`).
//!
//! The PS2 blends in the frame buffer's own 8-bit values, which go to the
//! screen as they are; Bevy samples and blends in linear light. So these
//! materials sample their textures raw (`Rgba8Unorm`, the values the GS
//! reads: [`texture::decode_raw`]), do the GS's integer sums in the shader
//! and hand the result to Bevy converted to linear, which the sRGB target
//! turns back into the same 8-bit value.
//!
//! [`texture::decode_raw`]: ssx3_formats::world::texture::decode_raw

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use ssx3_formats::world::texture::Texture;

pub struct GsPlugin;

impl Plugin for GsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "gs_terrain.wgsl");
        app.add_plugins(MaterialPlugin::<TerrainMaterial>::default());
    }
}

/// A raw texture as an image: the GS's values, unconverted.
pub fn raw_image(t: Texture, clamp: bool) -> Image {
    let mut image = Image::new(
        Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        t.rgba,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    if clamp {
        let mut s = ImageSamplerDescriptor::linear();
        s.set_address_mode(ImageAddressMode::ClampToEdge);
        image.sampler = ImageSampler::Descriptor(s);
    }
    image
}

/// A terrain patch's two passes (`bezier_draw_cached_patch` `0x38C5C0`, the
/// kind-1 VU program's routines 310 and 390, `docs/code/render.md`, *Terrain
/// lighting*): the texture modulated by the vertex colour 0x80, written as it
/// is (ALPHA_1 mode 1, Cs); then the lightmap, also modulated by 0x80, blended
/// over it with ALPHA_2 mode 8, (Cd − Cs) × As (`0x361FC8`'s 0x81), under
/// COLCLAMP 1 (the frame's draw environment, `0x382630`): per channel
/// `clamp((T − L.rgb) × L.a >> 7, 0, 255)`. No alpha test: every patch is
/// solid, whatever its texture's alpha.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct TerrainMaterial {
    #[uniform(0)]
    pub params: TerrainParams,
    /// The patch's texture (`+0x1A0`), the first context's.
    #[texture(1)]
    #[sampler(2)]
    pub texture: Handle<Image>,
    /// Its lightmap (`+0x1A2`), the second context's, clamped both ways.
    #[texture(3)]
    #[sampler(4)]
    pub lightmap: Handle<Image>,
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct TerrainParams {
    /// 1 where the first context's texture is clamped (x: S, y: T), from the
    /// patch's flags 0x08 and 0x10 (header word 3's high half; CLAMP_1).
    pub clamp: UVec4,
}

impl TerrainParams {
    /// From the patch's header word 3: its high half holds material flags,
    /// 0x08 clamping S and 0x10 clamping T (`docs/code/render.md`).
    pub fn from_header(word3: u32) -> Self {
        let flags = word3 >> 16;
        TerrainParams { clamp: UVec4::new(flags >> 3 & 1, flags >> 4 & 1, 0, 0) }
    }
}

impl Material for TerrainMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/gs_terrain.wgsl".into()
    }
}
