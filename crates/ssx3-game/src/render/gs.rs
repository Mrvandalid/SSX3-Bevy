//! The world's surfaces drawn with the GS's arithmetic (`docs/code/render.md`).
//!
//! The PS2 blends in the frame buffer's own 8-bit values, which go to the
//! screen as they are. So the cameras composite in those values
//! (`CompositingSpace::Srgb`: an `Rgba8Unorm` frame, blended as it holds,
//! turned to the display's at the end; `gs_compositing`), and these
//! materials sample their textures raw (`Rgba8Unorm`, the values the GS
//! reads: [`texture::decode_raw`]), do the GS's integer sums in the shader
//! and write the result as it is, for the blend to work on.
//!
//! [`texture::decode_raw`]: ssx3_formats::world::texture::decode_raw

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, ColorWrites, CompareFunction, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use ssx3_formats::irradiance::LightSet;
use ssx3_formats::world::model::material_flag;
use ssx3_formats::world::texture::Texture;

pub struct GsPlugin;

impl Plugin for GsPlugin {
    fn build(&self, app: &mut App) {
        crate::mods::soft_seams::load_shader(app);
        app.add_plugins(crate::mods::looks::LooksPlugin);
        embedded_asset!(app, "gs_terrain.wgsl");
        embedded_asset!(app, "gs_terrain_vertex.wgsl");
        embedded_asset!(app, "gs_model.wgsl");
        embedded_asset!(app, "gs_rider.wgsl");
        embedded_asset!(app, "gs_terrain_shadow.wgsl");
        embedded_asset!(app, "gs_unlit.wgsl");
        app.add_plugins((
            MaterialPlugin::<TerrainMaterial>::default(),
            MaterialPlugin::<ModelMaterial>::default(),
            MaterialPlugin::<SkyMaterial>::default(),
            MaterialPlugin::<RiderMaterial>::default(),
            MaterialPlugin::<TerrainShadowMaterial>::default(),
            MaterialPlugin::<UnlitMaterial>::default(),
            crate::render::gs_layer7::Layer7Plugin,
            crate::render::gs_sort::GsSortPlugin,
            crate::render::gs_layers::GsLayersPlugin,
            crate::render::gs_frame::GsFramePlugin,
            crate::render::cable::CablePlugin,
        ));
    }
}

/// The GS draws both faces of everything, and its depth writes stay on for
/// blended draws too (render state word 1 bit 22 clear).
fn gs_pipeline(descriptor: &mut RenderPipelineDescriptor) {
    descriptor.primitive.cull_mode = None;
    if let Some(depth) = descriptor.depth_stencil.as_mut() {
        depth.depth_write_enabled = Some(true);
    }
}

/// The GS's alpha test fails a pixel but still draws it: AFAIL is FB_ONLY
/// (`gs_set_test` `0x3621A0`), so the pixel is blended into the frame buffer
/// as a passing one is, only its depth isn't written. A pipeline can't drop
/// the depth write per pixel, so an alpha-tested mesh is drawn twice: once
/// keeping the passing pixels with their depth, then (this pipeline, the
/// shader's `FB_ONLY`) the failing ones without it, blended, still tested
/// against the depth. The second draw sorts just after the first
/// ([`FB_ONLY_BIAS`]).
fn fb_only_pipeline(descriptor: &mut RenderPipelineDescriptor) {
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push("FB_ONLY".into());
    }
    if let Some(depth) = descriptor.depth_stencil.as_mut() {
        depth.depth_write_enabled = Some(false);
    }
}

/// The view's samples a pixel, for the `clean-edges` mod's seam in the
/// shaders (`SAMPLES`: the alpha test per sample, `looks.wgsl`,
/// `edge_cover`): with one sample (or the mod off, `looks_bindings.wgsl`'s
/// `edges_on`) the shaders test as the GS does.
fn samples_def(descriptor: &mut RenderPipelineDescriptor, samples: u32) {
    if samples > 1
        && let Some(fragment) = descriptor.fragment.as_mut()
    {
        fragment.shader_defs.push(bevy::shader::ShaderDefVal::UInt("SAMPLES".into(), samples));
    }
}

/// How much nearer (metres) a mesh's failing pixels' draw sorts than its
/// passing ones' (Bevy sorts the blended draws by distance plus this), so it
/// comes straight after them.
const FB_ONLY_BIAS: f32 = 0.01;

/// How much nearer (metres) a blend's part past the source sorts
/// ([`ModelMaterial::carry`]): after the mesh's passing and failing pixels.
const CARRY_BIAS: f32 = 0.02;

/// How much nearer (metres) a blended mesh's environment map sorts
/// ([`ModelMaterial::env_pass`]): after its carry.
const ENV_BIAS: f32 = 0.03;

/// How much nearer (metres) the depth its environment map's passing pixels
/// write sorts ([`ModelMaterial::env_depth`]): after the map's colours.
const ENV_DEPTH_BIAS: f32 = 0.04;

/// How much farther (metres) a blended draw of the opaque bucket sorts
/// ([`ModelMaterial::unsorted`]): the riders' opaque parts' band (layer 4's
/// opaque bucket in the blended phase), where `crate::render::gs_sort` orders them
/// by kind and texture: a flag grid (kind 3) before the riders (kind 6).
const UNSORTED_BIAS: f32 = crate::render::gs_layers::RIDER_OPAQUE;

/// How much farther (metres) a draw of the alpha-tested bucket sorts
/// ([`ModelMaterial::tested`]): after the opaque bucket's blended draws
/// ([`UNSORTED_BIAS`]), before every depth-sorted one. The game sends its
/// records by bucket before the depth key (opaque 0x3FF, tested 0x3FE,
/// sorted the key, 0–1023: `render_sort_key` `0x363D08`), so a crowd behind
/// a stand's glass is down before the glass blends over it and writes its
/// depth, whatever their objects' keys.
const TESTED_BIAS: f32 = -5.0e4;

/// [`ModelParams::fix`] for a draw with the material's own blend.
const NO_FIX: Vec4 = Vec4::new(-1.0, 0.0, 0.0, 0.0);

/// A fade's FIX / 128 (`gfx_draw_model`, `0x37FCD8`–`0x37FD1C`): the fade ×
/// 128 truncated (`cvt.w.s`) and its low byte kept.
pub fn fix(fade: f32) -> f32 {
    f32::from(((fade * 128.0) as i32 & 0xFF) as u8) / 128.0
}

/// A sprite of the scripts' (`world.rs`: the particle clouds, halos and the
/// crowds' flashes) as the GS draws it: its raw texture MODULATEd by the
/// vertex colour in 8-bit values (T × C >> 7, alpha too, 1.0 being 0x80),
/// under one of the particles' blends (`0x44B020` → `gs_set_alpha`): 0
/// ALPHA mode 7, Cs × As + Cd; 1 mode 5, (Cs − Cd) × As + Cd; 2 mode 9,
/// Cd − Cs × As. Under mode 5 the alpha can pass 0x80 (a vertex alpha past
/// 1.0, or the textures `star`, `nois` and `env0`–`env3`, up to 0xFF), and
/// the blend carries past the source as a model's does: the blended draw
/// is premultiplied and its pixels past the source left to a second draw
/// that reads the frame ([`UnlitMaterial::carry`], as
/// [`ModelMaterial::carry`]).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(UnlitKey)]
pub struct UnlitMaterial {
    #[texture(0)]
    #[sampler(1)]
    pub texture: Option<Handle<Image>>,
    /// x: the blend (0 added, 1 blended, 2 taken off).
    #[uniform(2)]
    pub blend: UVec4,
    /// The second draw of a mode-5 blend's part past the source
    /// ([`UnlitMaterial::carry`]).
    pub carry: bool,
}

/// What specialises a sprite's pipeline: its blend, and whether it is the
/// carry's draw.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnlitKey {
    blend: u32,
    carry: bool,
}

impl From<&UnlitMaterial> for UnlitKey {
    fn from(m: &UnlitMaterial) -> Self {
        UnlitKey { blend: m.blend.x, carry: m.carry }
    }
}

impl UnlitMaterial {
    pub fn new(texture: Option<Handle<Image>>, blend: u8) -> Self {
        UnlitMaterial { texture, blend: UVec4::new(u32::from(blend), 0, 0, 0), carry: false }
    }

    /// The second draw of a blended (mode 5) sprite whose alpha passes 0x80:
    /// where it does, the first leaves the frame as it was and this one
    /// blends in the shader from the frame's copy, the GS's
    /// (Cs − Cd) × As >> 7 + Cd ([`ModelMaterial::carry`]). `None` for the
    /// other blends, whose alpha the shader applies itself.
    pub fn carry(&self) -> Option<Self> {
        (self.blend.x == 1).then(|| UnlitMaterial { carry: true, ..self.clone() })
    }
}

/// A corner of an [`UnlitMaterial`] sprite as its mesh carries it, in the
/// normal: its offset from the sprite's centre (the position) along the
/// view's right and up (metres), and the cap (`cap`, in multiples of 64
/// pixels of the 512 × 512 frame each way) the offset may reach at the
/// centre's depth, as the VU1 program caps its sprites; below 0, none. The
/// shader turns it to face the view drawing it, that view's camera as the
/// frame draws it: the game builds its sprites on the screen of the camera
/// it draws with.
pub fn sprite_corner(right: f32, up: f32, cap: f32) -> [f32; 3] {
    [right, up, cap]
}

impl Material for UnlitMaterial {
    /// The corners turned to the view ([`sprite_corner`]).
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_unlit.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_unlit.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.blend.x == 1 { AlphaMode::Blend } else { AlphaMode::Add }
    }

    fn depth_bias(&self) -> f32 {
        if self.carry { CARRY_BIAS } else { 0.0 }
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        let key = key.bind_group_data;
        let Some(fragment) = descriptor.fragment.as_mut() else { return Ok(()) };
        if key.carry {
            fragment.shader_defs.push("CARRY".into());
        }
        let operation = match key.blend {
            0 => BlendOperation::Add,
            2 => BlendOperation::ReverseSubtract,
            _ => {
                // Mode 5: premultiplied up to 1; past it the carry's draw,
                // blended in the shader from the frame's copy
                // (`crate::render::gs_frame`) and written as it is.
                if let Some(target) = fragment.targets.first_mut().and_then(|t| t.as_mut()) {
                    target.blend = if key.carry { None } else { Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING) };
                }
                return Ok(());
            }
        };
        if let Some(target) = fragment.targets.first_mut().and_then(|t| t.as_mut()) {
            // The shader gives Cs × As >> 7: added (mode 7) or taken off
            // the frame (mode 9); the frame's alpha kept.
            target.blend = Some(BlendState {
                color: BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation },
                alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
            });
        }
        Ok(())
    }
}

/// The cameras' compositing: in the frame's own 8-bit values, as the GS
/// blends (the 3D views and the HUD's, which shares their frame).
pub fn gs_compositing() -> bevy::camera::CompositingSpace {
    bevy::camera::CompositingSpace::Srgb
}

/// A texture's TEX1 K as the shaders add it to log₂ of the depth: the
/// sixteenths of [`ssx3_formats::world::texture::mip_k`] (`tex_register_shape`
/// `0x37C400`, L 0).
pub fn mip_k(k: i32) -> f32 {
    k as f32 / 16.0
}

/// `tex_register`'s K (`DEFAULT_MIP_K`, −11.5625) for both textures, where
/// a material has no texture of the world's to take one from.
pub const DEFAULT_LOD: Vec4 = Vec4::new(-11.5625, -11.5625, 0.0, 0.0);

/// A raw texture as an image: the GS's values, unconverted, with its
/// mipmap levels, which the shaders pick by depth as the GS does (`gs_lod`).
/// It keeps the app's default sampler (linear, repeating, trilinear between
/// levels; see `main`): a sampler per image, hundreds of them, once stopped
/// the terrain from drawing, so the shaders clamp where the GS's CLAMP
/// registers do.
pub fn raw_image(t: Texture) -> Image {
    let levels = 1 + t.mips.len() as u32;
    let mut data = t.rgba;
    t.mips.into_iter().for_each(|m| data.extend(m));
    let mut image = Image::new_uninit(Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD);
    image.texture_descriptor.mip_level_count = levels;
    image.data = Some(data);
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
///
/// A patch with flag 0x20 or 0x40 takes a third pass right after its own,
/// the environment pass (`bezier_draw_env_pass` `0x38CCB8`): `env`,
/// clamped both ways, at coordinates the kind-1 program's routine 377 makes
/// from the vertex normals (the shader, from the camera's position, as
/// `bezier_man_flush` builds the matrix), added with ALPHA_2 mode 17,
/// `Cs × Ad >> 7 + Cd` (flag 0x40; Ad the texture's alpha, which the first
/// pass left in the frame: the second context's FRAME masks the alpha, so
/// the lightmap pass doesn't write it), or mode 2, `Cs + Cd`. Its meshes carry the
/// normals (Bevy's axes).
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
    /// The environment pass's texture (`+0x1A4`), none without the pass.
    #[texture(5)]
    #[sampler(6)]
    pub env: Option<Handle<Image>>,
    /// The patches not drawn this frame, a bit each by the patch's index
    /// (`crate::render::tess`: past their list's limit or behind an occluder),
    /// shared by every terrain material.
    #[storage(7, read_only)]
    pub hidden: Handle<bevy::render::storage::ShaderBuffer>,
    /// The `soft-seams` mod's table (`crate::mods::soft_seams`), shared by every
    /// terrain material: its first word 0 (the mod off) leaves the texel as
    /// it is.
    #[storage(9, read_only)]
    pub seams: Handle<ShaderBuffer>,
    /// The mod's texture arrays (none with it off: the fallback, unread).
    #[texture(10, dimension = "2d_array")]
    #[sampler(14)]
    pub seam_0: Option<Handle<Image>>,
    #[texture(11, dimension = "2d_array")]
    pub seam_1: Option<Handle<Image>>,
    #[texture(12, dimension = "2d_array")]
    pub seam_2: Option<Handle<Image>>,
    #[texture(13, dimension = "2d_array")]
    pub seam_3: Option<Handle<Image>>,
    /// The presentation mods' sampler and table (`crate::mods::looks`), the same
    /// for every material: with the mods off the shader reads only the
    /// table's zeros. The sampler's image is never read.
    #[texture(15, visibility(fragment))]
    #[sampler(16, visibility(fragment))]
    pub sharp: Handle<Image>,
    #[storage(17, read_only, visibility(fragment))]
    pub looks: Handle<ShaderBuffer>,
    /// The `smooth-lightmaps` mod's patches' lightmap rectangles
    /// (`crate::mods::looks`).
    #[storage(18, read_only, visibility(fragment))]
    pub lightmap_rects: Handle<ShaderBuffer>,
    /// The `reflections` mod's capture and table (`crate::mods::reflections`),
    /// the same for every material: with the mod off the table is zeros and
    /// the shader reads nothing else.
    #[texture(19, visibility(fragment))]
    #[sampler(20, visibility(fragment))]
    pub reflect_scene: Handle<Image>,
    #[storage(21, read_only, visibility(fragment))]
    pub reflect: Handle<ShaderBuffer>,
}

/// Each terrain vertex's patch, its index among the world's patches, for
/// [`TerrainMaterial::hidden`].
pub const ATTRIBUTE_PATCH: bevy::mesh::MeshVertexAttribute = bevy::mesh::MeshVertexAttribute::new("SSX3_Patch", 0x5533_0001, bevy::render::render_resource::VertexFormat::Uint32);

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct TerrainParams {
    /// 1 where the first context's texture is clamped (x: S, y: T), from the
    /// patch's flags 0x08 and 0x10 (header word 3's high half; CLAMP_1).
    pub clamp: UVec4,
    /// x: 1 when the patch takes the environment pass (flags 0x20, 0x40);
    /// y: 1 when it blends by the destination alpha (flag 0x40, mode 17).
    pub env: UVec4,
    /// The viewer's switches (`crate::render::passes`): x the lightmap pass off, y
    /// the environment pass off.
    pub off: UVec4,
    /// The mipmap's K / 16 ([`mip_k`]): x the texture's, y the environment
    /// map's; z, w the `hd-textures` mod's level offsets for them, added in
    /// the shader (0 without it; `crate::mods::hd`).
    pub lod: Vec4,
}

impl TerrainParams {
    /// From the patch's header word 3: its high half holds material flags,
    /// 0x08 clamping S and 0x10 clamping T, 0x20 and 0x40 asking for the
    /// environment pass (`docs/code/render.md`).
    pub fn from_header(word3: u32) -> Self {
        let flags = word3 >> 16;
        TerrainParams { clamp: UVec4::new(flags >> 3 & 1, flags >> 4 & 1, 0, 0), env: UVec4::new(u32::from(flags & 0x60 != 0), flags >> 6 & 1, 0, 0), off: UVec4::ZERO, lod: DEFAULT_LOD }
    }

    /// Whether the patch with this header word 3 takes the environment pass.
    pub fn has_env(word3: u32) -> bool {
        word3 >> 16 & 0x60 != 0
    }
}

impl Material for TerrainMaterial {
    /// Bevy's own vertex shader with the far plane's clip test
    /// (`docs/code/render.md`, *The clip test*).
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_terrain_vertex.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_terrain.wgsl".into()
    }

    /// The vertices' patch index ([`ATTRIBUTE_PATCH`]) at location 8, when
    /// the mesh has it, for the shader's [`TerrainMaterial::hidden`] test
    /// and the `soft-seams` mod's seam.
    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        gs_pipeline(descriptor);
        if layout.0.contains(ATTRIBUTE_PATCH) {
            descriptor.vertex.shader_defs.push("TERRAIN_PATCH".into());
            patch_index(descriptor, layout)?;
        }
        Ok(())
    }
}

/// A terrain mesh's vertices with their patch index ([`ATTRIBUTE_PATCH`])
/// at location 8, and `PATCH_INDEX` for both shaders: the vertex shader
/// passes the index on (`gs_terrain_vertex.wgsl`) for the `soft-seams` mod's
/// seam in the fragment shaders (`soft_seams.wgsl`).
fn patch_index(descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef) -> Result<(), SpecializedMeshPipelineError> {
    let mut attributes = vec![Mesh::ATTRIBUTE_POSITION.at_shader_location(0)];
    if layout.0.contains(Mesh::ATTRIBUTE_NORMAL) {
        attributes.push(Mesh::ATTRIBUTE_NORMAL.at_shader_location(1));
    }
    if layout.0.contains(Mesh::ATTRIBUTE_UV_0) {
        attributes.push(Mesh::ATTRIBUTE_UV_0.at_shader_location(2));
    }
    if layout.0.contains(Mesh::ATTRIBUTE_UV_1) {
        attributes.push(Mesh::ATTRIBUTE_UV_1.at_shader_location(3));
    }
    attributes.push(ATTRIBUTE_PATCH.at_shader_location(8));
    descriptor.vertex.buffers = vec![layout.0.get_layout(&attributes)?];
    descriptor.vertex.shader_defs.push("PATCH_INDEX".into());
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push("PATCH_INDEX".into());
    }
    Ok(())
}

/// Terrain patches drawn once more per rider shadow reaching them
/// (`bezier_draw_shadow_pass` `0x38CF98`, `crate::render::shadow`): the same
/// geometry as the patches' [`TerrainMaterial`], whose two passes this
/// repeats, then for each shadow in `mask` the pass the game adds: the
/// shadow texture (clamped, at the shadow's texture matrix applied to the
/// position, the kind-1 program's routine 364) MODULATEd by 0x80 and
/// blended with ALPHA_2 mode 8 at As = 0x80, so `pixel − texel` held to 0.
/// The six riders' shadow textures sit side by side in one image. Drawn
/// where the depth equals the terrain's, over it.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct TerrainShadowMaterial {
    #[uniform(0)]
    pub params: TerrainShadowParams,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub lightmap: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub shadows: Handle<Image>,
    /// The patches' environment pass texture ([`TerrainMaterial::env`]).
    #[texture(7)]
    #[sampler(8)]
    pub env: Option<Handle<Image>>,
    /// The `soft-seams` mod's table (`crate::mods::soft_seams`), shared by every
    /// terrain material: its first word 0 (the mod off) leaves the texel as
    /// it is.
    #[storage(9, read_only)]
    pub seams: Handle<ShaderBuffer>,
    /// The mod's texture arrays (none with it off: the fallback, unread).
    #[texture(10, dimension = "2d_array")]
    #[sampler(14)]
    pub seam_0: Option<Handle<Image>>,
    #[texture(11, dimension = "2d_array")]
    pub seam_1: Option<Handle<Image>>,
    #[texture(12, dimension = "2d_array")]
    pub seam_2: Option<Handle<Image>>,
    #[texture(13, dimension = "2d_array")]
    pub seam_3: Option<Handle<Image>>,
    /// The presentation mods' sampler and table (`crate::mods::looks`), the same
    /// for every material: with the mods off the shader reads only the
    /// table's zeros. The sampler's image is never read.
    #[texture(15, visibility(fragment))]
    #[sampler(16, visibility(fragment))]
    pub sharp: Handle<Image>,
    #[storage(17, read_only, visibility(fragment))]
    pub looks: Handle<ShaderBuffer>,
    /// The `smooth-lightmaps` mod's patches' lightmap rectangles
    /// (`crate::mods::looks`).
    #[storage(18, read_only, visibility(fragment))]
    pub lightmap_rects: Handle<ShaderBuffer>,
    /// The `reflections` mod's capture and table (`crate::mods::reflections`),
    /// the same for every material: with the mod off the table is zeros and
    /// the shader reads nothing else.
    #[texture(19, visibility(fragment))]
    #[sampler(20, visibility(fragment))]
    pub reflect_scene: Handle<Image>,
    #[storage(21, read_only, visibility(fragment))]
    pub reflect: Handle<ShaderBuffer>,
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct TerrainShadowParams {
    /// The patches' CLAMP_1 ([`TerrainParams::clamp`]).
    pub clamp: UVec4,
    /// Their environment pass ([`TerrainParams::env`]): the shadows are
    /// taken off the pixel it has left.
    pub env: UVec4,
    /// The viewer's switches ([`TerrainParams::off`]).
    pub off: UVec4,
    /// x: a bit per shadow drawn over these patches, in the records' order.
    pub mask: UVec4,
    /// Each shadow's texture matrix (game axes, cm, on column vectors).
    pub texture: [Mat4; 6],
    /// The patches' mipmap K ([`TerrainParams::lod`]).
    pub lod: Vec4,
}

impl Material for TerrainShadowMaterial {
    /// The patches' own ([`TerrainMaterial`]), so that the depths agree.
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_terrain_vertex.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_terrain_shadow.wgsl".into()
    }

    /// The blended phase, so it comes after the terrain it lies on.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Behind anything else blended but the sky.
    fn depth_bias(&self) -> f32 {
        -9.0e5
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The patch index too where the overlay's mesh has it (the
    /// `soft-seams` mod on, `crate::render::shadow`).
    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        if layout.0.contains(ATTRIBUTE_PATCH) {
            patch_index(descriptor, layout)?;
        }
        descriptor.primitive.cull_mode = None;
        if let Some(fragment) = descriptor.fragment.as_mut() {
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = None;
            }
        }
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            // Only on the terrain's own depth (GEQUAL, reversed), leaving it.
            depth.depth_write_enabled = Some(false);
            depth.depth_compare = Some(CompareFunction::GreaterEqual);
        }
        Ok(())
    }
}

/// A world model's mesh as `gfx_draw_model` (`0x37DD78`) draws it: its
/// texture MODULATEd by the vertex colour (TEX0 TFX 0, TCC 1: per channel
/// `min(T × C >> 7, 255)`, alpha `T.a × C.a >> 7`), under the material's
/// state ([`ModelState`]). C is the instance's own colours
/// ([`ssx3_formats::world::model::instance_colours`], which the kind-3
/// program's unlit outputs send as they are), or on a lit instance its light
/// set evaluated at each vertex's normal ([`LightSet::colour`], in the
/// vertex shader); a mesh with neither takes 0x80, the texture as it is.
/// An alpha-tested mesh is drawn a second time with [`ModelMaterial::failing`]
/// ([`fb_only_pipeline`]).
///
/// A mesh whose material asks for an environment map and whose batches
/// take the kind-3 program's second pass ([`ModelMaterial::with_env`]) gets
/// it in the same shader: the second pass redraws each batch in the second
/// context (VU 31's PRIM 0x25C/0x25D) with the material's second texture,
/// clamped both ways, MODULATEd by the same vertex colours, at coordinates
/// from the normals (routine 413 through the matrix `gfx_draw_model` builds
/// for model flag 2, in the vertex shader) or else the mesh's own, and
/// blends it ALPHA_2 mode 2 (`Cs + Cd`) or 17 (`Cs × Ad >> 7 + Cd`, Ad the
/// alpha the first pass wrote: the second context's FRAME masks the alpha,
/// FBMSK 0xFF000000, so the second pass keeps it). On a blended mesh the
/// map is a draw of its own after the blend ([`ModelMaterial::env_pass`]),
/// adding to the frame's 8-bit values as the second context's pass does.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(ModelKey)]
pub struct ModelMaterial {
    #[uniform(0)]
    pub params: ModelParams,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Option<Handle<Image>>,
    /// The environment map: the material's second texture, the second
    /// context's; none without the second pass.
    #[texture(3)]
    #[sampler(4)]
    pub env: Option<Handle<Image>>,
    /// Blended (ALPHA_1 mode 5) rather than written as is (mode 1).
    pub blend: bool,
    /// Draws the pixels failing the alpha test, without depth writes.
    pub failing: bool,
    /// The model has flag 8 (`gfx_draw_model`): drawn on layer 7, after the
    /// depth fog, added (ALPHA_1 mode 7) without depth writes, by
    /// `crate::render::gs_layer7` rather than with the other models.
    pub layer7: bool,
    /// The second draw of a blend's part past the source
    /// ([`ModelMaterial::carry`]).
    pub carry: bool,
    /// The depth pre-pass of a faded draw ([`ModelMaterial::faded`]).
    pub prepass: bool,
    /// A blended mesh's environment map, its own draw after the mesh's
    /// ([`ModelMaterial::env_pass`]).
    pub env_pass: bool,
    /// The depth the second context's pass writes where its own alpha test
    /// passes ([`ModelMaterial::env_depth`]).
    pub env_depth: bool,
    /// Drawn in the opaque bucket though blended (a flag's grid,
    /// [`ModelMaterial::flag_grid`]): first among the blended draws.
    pub unsorted: bool,
    /// In the alpha-tested bucket ([`ModelState::tested`]): after the
    /// opaque bucket's blended draws, before every depth-sorted one.
    pub tested: bool,
    /// An unblended mesh drawn in the blended phase's opaque band rather
    /// than binned before it: its texture bits are below a flag grid's, so
    /// the game draws it after the grid (`crate::world::late_models`).
    pub late: bool,
    /// Where its slot's values are (`crate::render::dynamic`).
    #[storage(9, read_only, visibility(vertex, fragment))]
    pub slots: Handle<ShaderBuffer>,
    /// The presentation mods' sampler and table (`crate::mods::looks`), the same
    /// for every material: with the mods off the shader reads only the
    /// table's zeros. The sampler's image is never read.
    #[texture(15, visibility(fragment))]
    #[sampler(16, visibility(fragment))]
    pub sharp: Handle<Image>,
    #[storage(17, read_only, visibility(fragment))]
    pub looks: Handle<ShaderBuffer>,
    /// The `reflections` mod's capture and table (`crate::mods::reflections`),
    /// the same for every material: with the mod off the table is zeros and
    /// the shader reads nothing else.
    #[texture(19, visibility(fragment))]
    #[sampler(20, visibility(fragment))]
    pub reflect_scene: Handle<Image>,
    #[storage(21, read_only, visibility(fragment))]
    pub reflect: Handle<ShaderBuffer>,
}

/// What a [`ModelMaterial`]'s pipeline depends on: whether it draws the
/// pixels failing its alpha test ([`fb_only_pipeline`]), whether it blends
/// (premultiplied, its map left to [`ModelMaterial::env_pass`]), and which of
/// the extra draws it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelKey {
    failing: bool,
    /// Blended (mode 5 or a faded draw's mode 11), with the blend's part
    /// past the source left to a second draw ([`ModelMaterial::carry`]).
    premultiplied: bool,
    carry: bool,
    prepass: bool,
    env_pass: bool,
    env_depth: bool,
    /// Unblended in the blended phase ([`ModelMaterial::late`]).
    late: bool,
}

impl From<&ModelMaterial> for ModelKey {
    fn from(m: &ModelMaterial) -> Self {
        let blended = m.blend && !m.layer7 && !m.prepass;
        ModelKey { failing: m.failing, premultiplied: blended, carry: m.carry, prepass: m.prepass, env_pass: m.env_pass, env_depth: m.env_depth, late: m.late && !blended }
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct ModelParams {
    /// The texture's offset (a UVScrollModifier's, `ssx3_script`).
    pub uv_offset: Vec2,
    /// The alpha test: drawn only where the alpha is greater (ATST GREATER);
    /// negative for none.
    pub aref: f32,
    /// 1: lit by [`ModelParams::light`] (draw flag 1).
    pub lit: u32,
    /// 1 where the texture is clamped (x: S, y: T; material flags 0x08, 0x10).
    pub clamp: UVec4,
    /// The light set's ten coefficients ([`LightSet`]).
    pub light: [Vec4; 10],
    /// The viewer's switches (`crate::render::passes`): x 1 hides the model, y 1
    /// leaves out its environment map.
    pub off: UVec4,
    /// The environment map ([`ModelMaterial::with_env`]): x its blend
    /// ([`EnvBlend`] as 0, 1, 2); y 1 for coordinates from the normals
    /// (model flag 2), 0 for the mesh's own; z 1 when [`Self::env_centre`]
    /// is in the world's space.
    pub env: UVec4,
    /// The point the map is turned to face from (`gfx_draw_model`: the
    /// centre of the instance's box, `+0x60`–`+0x74`), Bevy axes, metres;
    /// w 1. An instance's own box never moves (nothing but its load writes
    /// it), so for it the point is in the world's space (`env.z` 1); a
    /// MultiSplineModifier's copy's box is its place ± a radius, so for a
    /// copy it is the mesh's own origin.
    pub env_centre: Vec4,
    /// The mipmap's K / 16 ([`mip_k`]): x the texture's, y the environment
    /// map's; z, w the `hd-textures` mod's level offsets for them, added in
    /// the shader (0 without it; `crate::mods::hd`).
    pub lod: Vec4,
    /// x: a faded draw's FIX / 128 (ALPHA_1 mode 11, [`ModelMaterial::faded`]);
    /// negative for the material's own blend.
    pub fix: Vec4,
    /// x: its slot (`crate::render::dynamic`), whose offset and light set the
    /// shader reads in place of [`ModelParams::uv_offset`] and
    /// [`ModelParams::light`]; 0 for none.
    pub dynamic: UVec4,
}

/// How the second pass blends the environment map (`gfx_draw_model`'s
/// ALPHA_2, `docs/code/render.md`, *Models*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvBlend {
    /// Mode 3, `Cd`: the second pass draws nothing (no map, or flags other
    /// than those below).
    None = 0,
    /// Mode 2, `Cs + Cd`: material flags 0x20, 0x22, 0x26.
    Add = 1,
    /// Mode 17, `Cs × Ad >> 7 + Cd`: 0x60, 0x62, 0x66.
    Masked = 2,
}

/// The render state a model's material asks for (`gfx_draw_model`, the
/// table in `docs/code/render.md`, *Models*), from its flags' alpha bits
/// (0x02 tested, 0x04 sorted; mesh flag 8 adds 0x04) and environment bits
/// (0x20 the map added, 0x40 it masked by the frame's alpha). Every state
/// tests depth GEQUAL and writes it, except for the pixels failing the alpha
/// test, which are drawn without it (AFAIL FB_ONLY, [`fb_only_pipeline`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelState {
    /// ALPHA_1 mode 5, (Cs − Cd) × As + Cd; else mode 1, Cs.
    pub blend: bool,
    /// ATST GREATER this; `None` for no test.
    pub aref: Option<u8>,
    /// ALPHA_2: the second pass's blend.
    pub env: EnvBlend,
    /// In the alpha-tested bucket (0x3FE, `render_sort_key` `0x363D08`):
    /// drawn after the opaque bucket and before every depth-sorted record,
    /// not sorted by depth ([`TESTED_BIAS`]).
    pub tested: bool,
}

impl ModelState {
    pub fn of(material_flags: u16, mesh_flags: u16) -> Self {
        let f = (material_flags | if mesh_flags & 8 != 0 { material_flag::ALPHA_BLEND } else { 0 }) & 0x66;
        let alpha = f & (material_flag::ALPHA_TEST | material_flag::ALPHA_BLEND);
        let masked_env = f & 0x40 != 0 && f & material_flag::ENV_MAP == 0;
        // The cases `gfx_draw_model` gives ALPHA_2 2 or 17; any other
        // (0x24 or 0x64 among them) keeps 3.
        let env = match f {
            0x20 | 0x22 | 0x26 => EnvBlend::Add,
            0x60 | 0x62 | 0x66 => EnvBlend::Masked,
            _ => EnvBlend::None,
        };
        if alpha == 0 && !masked_env {
            // Opaque: mode 1, no test.
            ModelState { blend: false, aref: None, env, tested: false }
        } else if f == material_flag::ALPHA_TEST {
            // The alpha-tested bucket: mode 5, GREATER than 92.
            ModelState { blend: true, aref: Some(92), env, tested: true }
        } else {
            // Sorted by depth: mode 5, GREATER than 20.
            ModelState { blend: true, aref: Some(20), env, tested: false }
        }
    }
}

impl ModelMaterial {
    pub fn new(texture: Option<Handle<Image>>, material_flags: u16, mesh_flags: u16) -> Self {
        let state = ModelState::of(material_flags, mesh_flags);
        let clamp = UVec4::new(u32::from(material_flags >> 3 & 1), u32::from(material_flags >> 4 & 1), 0, 0);
        let params = ModelParams {
            uv_offset: Vec2::ZERO,
            aref: state.aref.map_or(-1.0, f32::from),
            lit: 0,
            clamp,
            light: [Vec4::ZERO; 10],
            off: UVec4::ZERO,
            env: UVec4::ZERO,
            env_centre: Vec4::W,
            lod: DEFAULT_LOD,
            fix: NO_FIX,
            dynamic: UVec4::ZERO,
        };
        ModelMaterial {
            params,
            texture,
            env: None,
            blend: state.blend,
            failing: false,
            layer7: false,
            carry: false,
            prepass: false,
            env_pass: false,
            env_depth: false,
            unsorted: false,
            tested: state.tested,
            late: false,
            slots: crate::render::dynamic::MODEL_SLOTS,
            sharp: crate::mods::looks::SHARP_SAMPLER,
            looks: crate::mods::looks::LOOKS,
            reflect_scene: crate::mods::reflections::SCENE,
            reflect: crate::mods::reflections::PARAMS,
        }
    }

    /// For a model with flag 8 ([`world::model::model_flag::NO_Z_WRITE`]):
    /// `gfx_draw_model` (`0x37DD78`) pushes a state on layer 7 with Z writes
    /// off, and sets each mesh's ALPHA_1 to mode 7 (Cs × As + Cd) and
    /// ALPHA_2 to 3 (no second pass) over the material's: drawn by
    /// `crate::render::gs_layer7`. The alpha test it keeps changes nothing there
    /// (a failing pixel is drawn without its depth, which isn't written).
    ///
    /// [`world::model::model_flag::NO_Z_WRITE`]: ssx3_formats::world::model::model_flag::NO_Z_WRITE
    pub fn on_layer7(mut self) -> Self {
        self.layer7 = true;
        self.blend = true;
        self.params.aref = -1.0;
        self.params.env = UVec4::ZERO;
        self.env = None;
        self
    }

    /// With the environment map `env` (the material's second texture), for a
    /// mesh whose batches take the second pass ([`world::model::Mesh::second_pass`]);
    /// `facing` for coordinates from the normals (model flag 2,
    /// [`world::model::model_flag::ENV_FACING`]), the map centred on
    /// [`ModelMaterial::set_env_centre`]'s point. Nothing changes where the
    /// material's flags leave ALPHA_2 at 3.
    ///
    /// [`world::model::Mesh::second_pass`]: ssx3_formats::world::model::Mesh::second_pass
    /// [`world::model::model_flag::ENV_FACING`]: ssx3_formats::world::model::model_flag::ENV_FACING
    pub fn with_env(mut self, env: Option<Handle<Image>>, material_flags: u16, mesh_flags: u16, facing: bool) -> Self {
        let blend = ModelState::of(material_flags, mesh_flags).env;
        if blend != EnvBlend::None && env.is_some() {
            self.params.env = UVec4::new(blend as u32, u32::from(facing), 0, 0);
            self.env = env;
        }
        self
    }

    /// Whether its environment map is turned to face the camera from a point.
    pub fn env_facing(&self) -> bool {
        self.params.env.x != 0 && self.params.env.y != 0
    }

    /// The point its environment map faces the camera from, in the world's
    /// space (Bevy axes, metres): an instance's box's centre where the disc
    /// put it, wherever the instance moves.
    pub fn set_env_centre(&mut self, centre: Vec3) {
        self.params.env_centre = centre.extend(1.0);
        self.params.env.z = 1;
    }

    /// The second draw of an alpha-tested mesh: the pixels failing the test,
    /// blended without depth writes ([`fb_only_pipeline`]). `None` with no test.
    pub fn failing(&self) -> Option<Self> {
        (self.params.aref >= 0.0).then(|| ModelMaterial { failing: true, ..self.clone() })
    }

    /// The second draw of a blended mesh whose alpha can pass 0x80: the GS
    /// blends (Cs − Cd) × As >> 7 + Cd with As up to 0xFF, so past 0x80 the
    /// blend carries past the source, Cs × As − Cd × (As − 1) in 1.0s. A
    /// unorm target holds the shader's output to 1 and the GPU's blend
    /// factors can't go negative, so the blended draw leaves such a pixel as
    /// it was (its depth written where it passes the test), and this draw,
    /// just after it ([`CARRY_BIAS`]), blends it in the shader (`CARRY`):
    /// the GS's integers, Cd read from a copy of the frame taken just before
    /// it (`crate::render::gs_frame`), the product floored and the sum held to
    /// 0–255 (COLCLAMP), written as it is. `None` for a material not
    /// blended.
    pub fn carry(&self) -> Option<Self> {
        (self.blend && !self.layer7).then(|| ModelMaterial { carry: true, failing: false, ..self.clone() })
    }

    /// The second context's pass of a blended mesh with an environment map,
    /// a draw of its own after the mesh's passing and failing pixels and its
    /// carry ([`ENV_BIAS`]): the map MODULATEd by the vertex colours (and
    /// × the first pass's alpha for mode 17) added to what the blend left
    /// in the frame, held at 255 (COLCLAMP), the frame's alpha kept (FBMSK),
    /// on every pixel of the mesh passing GEQUAL without writing depth.
    /// `None` for a mesh not blended or without a map (the blended draws
    /// themselves add none).
    pub fn env_pass(&self) -> Option<Self> {
        (self.blend && !self.layer7 && self.params.env.x != 0).then(|| ModelMaterial { env_pass: true, carry: false, failing: false, ..self.clone() })
    }

    /// The depth the second context's pass writes on an alpha-tested mesh
    /// with a map: `gs_set_test` (`0x3621A0`) and `gs_set_zbuf` (`0x362128`)
    /// set TEST_2 and ZBUF_2 as TEST_1 and ZBUF_1 (`renderer_set_state`
    /// `0x3636E8`), so the map's pass tests its own alpha, the map's MODULATEd
    /// by the vertex colour's (T.a × C.a >> 7), GREATER than the material's
    /// reference, and a pixel passing writes its depth, the mesh's own, where
    /// the first pass failed and left none. A draw of no colour after the
    /// map's ([`ENV_DEPTH_BIAS`]), its failing pixels left out. `None` for a
    /// mesh without a test or a map. (The maps on the disc are all alpha
    /// 0xFF, so on the glass of the start stands, material 0x27, the depth
    /// goes down wherever the instance's colour has its alpha bit.)
    pub fn env_depth(&self) -> Option<Self> {
        (self.blend && !self.layer7 && self.params.env.x != 0 && self.params.aref >= 0.0)
            .then(|| ModelMaterial { env_depth: true, env_pass: false, carry: false, failing: false, ..self.clone() })
    }

    /// A draw of a mesh `gfx_draw_model` (`0x37DD78`) is given a fade other
    /// than 1.0 (a MeshAnim's, `meshanim_draw` `0x3522D8`): each mesh drawn
    /// twice, first with ALPHA_1 mode 3 (nothing written but the depth: the
    /// pre-pass, `prepass`), then sorted with mode 11,
    /// (Cs − Cd) × FIX >> 7 + Cd, FIX = (int)(fade × 128) & 0xFF (`0x37FCC0`–`0x37FD20`, read in
    /// the disassembly): so a fade of 3.0 draws as 1.0 and 1.5 carries past
    /// the source ([`ModelMaterial::carry`]). The material's alpha test stays.
    pub fn faded(&self, fade: f32, prepass: bool) -> Self {
        let mut m = ModelMaterial { blend: true, prepass, tested: false, late: false, ..self.clone() };
        m.params.fix.x = fix(fade);
        m
    }

    /// A flag group's grid drawn with this (the flag's quad's) material:
    /// `flag_group_draw` (`0x34B478`) pushes a copy of the default state
    /// (`0x500E20`: the opaque bucket, ATST GREATER 0, Z writes on, ZTST
    /// GEQUAL, layer 4, both axes repeated) with ALPHA_1 mode 5, or with
    /// the group's fixed blend mode 11 at FIX 0xFF; the grid mesh's draw
    /// (`0x385730` → `gridmesh_draw` `0x385760`) takes only the material's
    /// texture (the i16 its record's second word points at) into that state,
    /// kind 3 unlit, no second pass. So none of the material's own flags
    /// count: no clamp, no environment map, its test and blend the state's.
    /// A pixel failing GREATER 0 has alpha 0, which mode 5 leaves as it was
    /// (mode 11 at 0xFF doesn't, but then the alpha test has failed only
    /// the depth write: [`ModelMaterial::failing`] on the result covers it).
    pub fn flag_grid(&self, fixed: bool) -> Self {
        let mut m = ModelMaterial::new(self.texture.clone(), 0x01, 0);
        m.blend = true;
        m.unsorted = true;
        m.params.aref = 0.0;
        m.params.lod = self.params.lod;
        if fixed {
            m.params.fix.x = fix(255.0 / 128.0);
        }
        m
    }

    /// Lit by `set` (draw flag 1: the kind-3 program's light routine).
    pub fn lit(mut self, set: &LightSet) -> Self {
        self.params.lit = 1;
        self.set_light(set);
        self
    }

    /// Its light set now `set` (a lit instance's, `crate::world::instance_light`).
    pub fn set_light(&mut self, set: &LightSet) {
        self.params.light = set.0.map(Vec4::from_array);
    }
}

impl Material for ModelMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_model.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_model.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        // The unblended meshes are binned in the alpha-mask phase, which
        // `crate::render::gs_layers` draws after the trails (layer 4 after 3); the
        // shader discards nothing for it.
        // One drawn after a flag's grid ([`ModelMaterial::late`]) in the
        // blended phase's opaque band, written as it is.
        if self.blend || self.late { AlphaMode::Blend } else { AlphaMode::Mask(0.0) }
    }

    fn depth_bias(&self) -> f32 {
        let pass = if self.env_depth {
            ENV_DEPTH_BIAS
        } else if self.env_pass {
            ENV_BIAS
        } else if self.carry {
            CARRY_BIAS
        } else if self.failing {
            FB_ONLY_BIAS
        } else {
            0.0
        };
        if self.unsorted || self.late {
            UNSORTED_BIAS + pass
        } else if self.tested {
            TESTED_BIAS + pass
        } else {
            pass
        }
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        gs_pipeline(descriptor);
        samples_def(descriptor, key.mesh_key.msaa_samples());
        if key.bind_group_data.failing {
            fb_only_pipeline(descriptor);
        }
        let key = key.bind_group_data;
        let Some(fragment) = descriptor.fragment.as_mut() else { return Ok(()) };
        let target = fragment.targets.first_mut().and_then(|t| t.as_mut());
        if key.env_depth {
            // The second context's depth where its alpha test passes: no
            // colour.
            fragment.shader_defs.push("ENV_DEPTH".into());
            if let Some(target) = target {
                target.blend = None;
                target.write_mask = ColorWrites::empty();
            }
            if let Some(depth) = descriptor.depth_stencil.as_mut() {
                depth.depth_write_enabled = Some(true);
            }
        } else if key.env_pass {
            // The second context's pass: added, the alpha kept, no depth.
            fragment.shader_defs.push("ENV_PASS".into());
            if let Some(target) = target {
                target.blend = Some(BlendState {
                    color: BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
                    alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
                });
            }
            if let Some(depth) = descriptor.depth_stencil.as_mut() {
                depth.depth_write_enabled = Some(false);
            }
        } else if key.prepass {
            // Mode 3: only the depth.
            if let Some(target) = target {
                target.blend = None;
                target.write_mask = ColorWrites::empty();
            }
        } else if key.carry {
            // The blend past the source, made in the shader from the frame's
            // copy (`crate::render::gs_frame`) and written as it is; its depth not
            // written.
            fragment.shader_defs.push("PREMULTIPLIED".into());
            fragment.shader_defs.push("CARRY".into());
            if let Some(target) = target {
                target.blend = None;
            }
            if let Some(depth) = descriptor.depth_stencil.as_mut() {
                depth.depth_write_enabled = Some(false);
            }
        } else if key.late {
            // Mode 1, as the binned ones: written as it is.
            if let Some(target) = target {
                target.blend = None;
            }
        } else if key.premultiplied {
            // Mode 5 (or 11), its map a draw of its own after it
            // ([`ModelMaterial::env_pass`]): the shader hands over T × As and
            // As, premultiplied; past 1 nothing ([`ModelMaterial::carry`]).
            fragment.shader_defs.push("PREMULTIPLIED".into());
            if let Some(target) = target {
                target.blend = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            }
        }
        Ok(())
    }
}

/// A rider's part as `gfx_draw_character` (`0x37A150`) draws it with the
/// kind-6 VU1 program: the rider's light set evaluated at each vertex's
/// normal in world axes, every channel × 255 (pair 554) and clamped, the
/// alpha too ([`ssx3_fx::light::colour`], in the vertex shader), and the
/// texture under HIGHLIGHT2 (TFX 3, set on each part's texture as it is
/// drawn, `0x37C708`): T × C >> 7 plus the vertex alpha, the rim lobe, so a
/// rim light; the alpha the texture's own. A part whose material is named
/// `alph…` or `ea…` (`charmodel_fixup` `0x386240`: flag 0x8000) is blended
/// (ALPHA_1 mode 5) where its alpha passes GREATER 92, sorted; any other is
/// written as it is (mode 1) with no test. The set is the rider's of this frame
/// (`crate::render::rider_light`). A blended part is drawn a second time with
/// [`RiderMaterial::failing`] ([`fb_only_pipeline`]). With `model_draw`'s
/// third or fourth argument set ([`RiderMaterial::set_additive`]) a part is
/// drawn sorted with ALPHA_1 mode 7, Cs × As + Cd: added by the texture's
/// alpha, with no alpha test. No environment map: the state's second texture (the part's
/// `envN` map) and ALPHA_2 mode 17 go unused, as nothing starts the kind-6
/// program's second pass (pair 6 → 363) in this build
/// (`docs/code/render.md`, *Characters*).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(RiderKey)]
pub struct RiderMaterial {
    #[uniform(0)]
    pub params: RiderParams,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Option<Handle<Image>>,
    pub blend: bool,
    /// Draws the pixels failing the alpha test, without depth writes.
    pub failing: bool,
    /// Drawn additively (ALPHA_1 mode 7).
    pub additive: bool,
    /// Where its slot's values are (`crate::render::dynamic`).
    #[storage(3, read_only, visibility(vertex))]
    pub slots: Handle<ShaderBuffer>,
    /// The presentation mods' sampler and table (`crate::mods::looks`), the same
    /// for every material: with the mods off the shader reads only the
    /// table's zeros. The sampler's image is never read.
    #[texture(15, visibility(fragment))]
    #[sampler(16, visibility(fragment))]
    pub sharp: Handle<Image>,
    #[storage(17, read_only, visibility(fragment))]
    pub looks: Handle<ShaderBuffer>,
}

/// What specialises a rider part's pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct RiderKey {
    failing: bool,
    additive: bool,
    opaque: bool,
}

impl From<&RiderMaterial> for RiderKey {
    fn from(m: &RiderMaterial) -> Self {
        RiderKey { failing: m.failing, additive: m.additive, opaque: m.opaque() }
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct RiderParams {
    /// ATST GREATER this; negative for no test.
    pub aref: f32,
    /// 1: blended (ALPHA_1 mode 5); 2: added (mode 7); either passes the
    /// texture's alpha / 128 to the blend.
    pub blend: u32,
    /// Its slot (`crate::render::dynamic`), whose light set the shader reads in
    /// place of [`RiderParams::light`]; 0 for none.
    pub slot: u32,
    /// The light set's ten coefficients ([`LightSet`]).
    pub light: [Vec4; 10],
}

impl RiderMaterial {
    /// A part of material slot `slot` (its 4-character name).
    pub fn new(texture: Option<Handle<Image>>, slot: &str) -> Self {
        let slot = slot.to_ascii_lowercase();
        let blend = slot.starts_with("alph") || slot.starts_with("ea");
        let params = RiderParams { aref: if blend { 92.0 } else { -1.0 }, blend: u32::from(blend), slot: 0, light: [Vec4::ZERO; 10] };
        RiderMaterial { params, texture, blend, failing: false, additive: false, slots: crate::render::dynamic::RIDER_SLOTS, sharp: crate::mods::looks::SHARP_SAMPLER, looks: crate::mods::looks::LOOKS }
    }

    /// `model_draw`'s argument for the part (`0x310368`: the third for the
    /// board's flex, part id 2, the fourth for the others): set, the part is
    /// added (mode 7) with no alpha test, so its second draw draws nothing;
    /// clear, its own blend and test. True when it changed.
    pub fn set_additive(&mut self, on: bool) -> bool {
        if self.additive == on {
            return false;
        }
        self.additive = on;
        self.params.blend = if on { 2 } else { u32::from(self.blend) };
        self.params.aref = if self.blend && !on { 92.0 } else { -1.0 };
        true
    }

    /// The second draw of a blended part: the pixels failing its alpha test,
    /// blended without depth writes ([`fb_only_pipeline`]). `None` with no test.
    pub fn failing(&self) -> Option<Self> {
        (self.params.aref >= 0.0).then(|| RiderMaterial { failing: true, ..self.clone() })
    }

    /// Written as it is (mode 1), in the opaque bucket.
    pub fn opaque(&self) -> bool {
        !self.blend && !self.additive
    }

    /// Lit by `set`.
    pub fn set_light(&mut self, set: &LightSet) {
        self.params.light = set.0.map(Vec4::from_array);
    }

    /// The same, lit by `set`.
    pub fn lit(mut self, set: &LightSet) -> Self {
        self.set_light(set);
        self
    }
}

impl Material for RiderMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_rider.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_rider.wgsl".into()
    }

    /// The blended phase for every part, the opaque ones too: the riders
    /// are on layer 4, after the board trails (`crate::render::gs_layers`), which
    /// Bevy's opaque phase comes before.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// An opaque part first of layer 4 ([`crate::render::gs_layers::RIDER_OPAQUE`]).
    fn depth_bias(&self) -> f32 {
        if self.opaque() {
            crate::render::gs_layers::RIDER_OPAQUE
        } else if self.failing {
            FB_ONLY_BIAS
        } else {
            0.0
        }
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        gs_pipeline(descriptor);
        samples_def(descriptor, key.mesh_key.msaa_samples());
        if key.bind_group_data.failing {
            fb_only_pipeline(descriptor);
        }
        if key.bind_group_data.opaque {
            // Mode 1: written as it is.
            for target in descriptor.fragment.iter_mut().flat_map(|f| f.targets.iter_mut()).flatten() {
                target.blend = None;
            }
        }
        if key.bind_group_data.additive
            && let Some(target) = descriptor.fragment.as_mut().and_then(|f| f.targets.first_mut()).and_then(|t| t.as_mut())
        {
            // Mode 7: Cs × As + Cd; the frame's alpha kept.
            target.blend = Some(BlendState {
                color: BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
                alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
            });
        }
        Ok(())
    }
}

/// The sky's meshes (`skybox_draw` `0x3535D8`, `crate::render::sky`): drawn as
/// [`ModelMaterial`]s are, but under the state the `SkyBox` pushes first:
/// layer 0, Z writes off and ZTST ALWAYS, so the sky goes down first and
/// everything after draws over it. Here it is drawn at the far plane where
/// nothing has been drawn yet (depth still cleared), first among the
/// blended draws, in the game's order among its own meshes ([`SkyMaterial::order`]).
/// The same picture: the opaque draws before it hide it where they are,
/// and the blended draws after it blend over it. With Z writes off an alpha
/// test changes nothing (its failing pixels are drawn all the same, AFAIL
/// FB_ONLY: [`fb_only_pipeline`]), so every pixel is drawn.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(SkyKey)]
pub struct SkyMaterial {
    #[uniform(0)]
    pub params: ModelParams,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Option<Handle<Image>>,
    /// Blended (ALPHA_1 mode 5) rather than written as is (mode 1).
    pub blend: bool,
    /// Its place in the sky's draw order (the draw records' sort,
    /// `render_sort_key` `0x363D08`; `crate::render::sky`).
    pub order: u32,
}

/// What a [`SkyMaterial`]'s pipeline depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkyKey {
    blend: bool,
}

impl From<&SkyMaterial> for SkyKey {
    fn from(m: &SkyMaterial) -> Self {
        SkyKey { blend: m.blend }
    }
}

impl SkyMaterial {
    pub fn new(texture: Option<Handle<Image>>, material_flags: u16, mesh_flags: u16, order: u32) -> Self {
        let ModelMaterial { params, texture, blend, .. } = ModelMaterial::new(texture, material_flags, mesh_flags);
        SkyMaterial { params, texture, blend, order }
    }
}

impl Material for SkyMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_model.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/render/gs_model.wgsl".into()
    }

    /// The blended phase, whatever the sky's own state: it runs after the
    /// opaque draws, and sorts by distance plus [`Material::depth_bias`].
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    /// Far behind anything else blended, the sky's meshes in their order.
    fn depth_bias(&self) -> f32 {
        -1.0e6 + 10.0 * self.order as f32
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        descriptor.vertex.shader_defs.push("SKY".into());
        if let Some(fragment) = descriptor.fragment.as_mut() {
            fragment.shader_defs.push("SKY".into());
            if !key.bind_group_data.blend {
                for target in fragment.targets.iter_mut().flatten() {
                    target.blend = None;
                }
            }
        }
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            // Only where the depth is still the cleared far plane, and
            // leaving it so: the GS's Z writes off.
            depth.depth_write_enabled = Some(false);
            depth.depth_compare = Some(CompareFunction::GreaterEqual);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_states_follow_the_table() {
        let s = ModelState::of;
        let none = EnvBlend::None;
        assert_eq!(s(0x01, 0), ModelState { blend: false, aref: None, env: none, tested: false });
        assert_eq!(s(0x03, 0), ModelState { blend: true, aref: Some(92), env: none, tested: true });
        assert_eq!(s(0x07, 0), ModelState { blend: true, aref: Some(20), env: none, tested: false });
        assert_eq!(s(0x03, 8), ModelState { blend: true, aref: Some(20), env: none, tested: false });
        assert_eq!(s(0x21, 0), ModelState { blend: false, aref: None, env: EnvBlend::Add, tested: false });
        assert_eq!(s(0x61, 0), ModelState { blend: false, aref: None, env: EnvBlend::Masked, tested: false });
        assert_eq!(s(0x27, 0), ModelState { blend: true, aref: Some(20), env: EnvBlend::Add, tested: false });
        assert_eq!(s(0x41, 0), ModelState { blend: true, aref: Some(20), env: none, tested: false });
        assert_eq!(s(0x19, 0), ModelState { blend: false, aref: None, env: none, tested: false });
    }

    #[test]
    fn the_tested_bucket_goes_before_the_sorted_one() {
        // `render_sort_key`: opaque 0x3FF, tested 0x3FE, sorted the depth
        // key: a crowd (0x03) is down before the stand's glass (0x27).
        let crowd = ModelMaterial::new(None, 0x03, 0);
        let glass = ModelMaterial::new(None, 0x27, 0);
        assert!(crowd.tested && !glass.tested);
        assert!(UNSORTED_BIAS < crowd.depth_bias() && crowd.depth_bias() < glass.depth_bias() - 1.0e3);
        // Its failing pixels just after it; a faded draw is sorted.
        assert!(crowd.failing().unwrap().depth_bias() > crowd.depth_bias());
        assert!(!crowd.faded(0.5, false).tested);
    }

    #[test]
    fn alpha_tested_draws_have_a_failing_pixels_draw() {
        // Every alpha test's failing pixels are drawn (AFAIL FB_ONLY), so
        // every tested state has a second draw; opaque ones have none.
        let failing = |flags| ModelMaterial::new(None, flags, 0).failing().map(|m| (m.failing, m.params.aref));
        assert_eq!(failing(0x01), None);
        assert_eq!(failing(0x03), Some((true, 92.0)));
        assert_eq!(failing(0x07), Some((true, 20.0)));
        let rider = |slot| RiderMaterial::new(None, slot).failing().map(|m| (m.failing, m.params.aref));
        assert_eq!(rider("bord"), None);
        assert_eq!(rider("alph"), Some((true, 92.0)));
        assert_eq!(rider("EA01"), Some((true, 92.0)));
    }

    #[test]
    fn a_rider_part_added_and_back() {
        // The board under a trick boost: added (mode 7, blend 2), sorted;
        // back to its own state after, a blended part to mode 5.
        let mut board = RiderMaterial::new(None, "bord");
        assert!(board.set_additive(true) && !board.set_additive(true));
        assert_eq!((board.params.blend, board.opaque()), (2, false));
        assert!(board.set_additive(false));
        assert_eq!((board.params.blend, board.opaque()), (0, true));
        let mut hair = RiderMaterial::new(None, "alph");
        hair.set_additive(true);
        assert_eq!(hair.params.aref, -1.0);
        hair.set_additive(false);
        assert_eq!((hair.params.blend, hair.params.aref), (1, 92.0));
    }
}
