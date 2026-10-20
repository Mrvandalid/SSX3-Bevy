//! A HUD quad whose alpha passes 1 (GO's first 0.6 s): the GS blends it
//! by mode 5, (Cs − Cd) × As >> 7 + Cd, with As = At × Av >> 7 up to 0xFF,
//! so where As passes 0x80 the frame's colour is taken off,
//! As·Cs − (As − 1)·Cd (`docs/code/render.md`, *Render states and the GS*;
//! the carry `crate::render::gs_frame` draws for the 3D's). A sprite's
//! blend holds the alpha to 1. The quad is drawn in three passes instead,
//! each pixel by one or the other side of 1:
//!
//! 0. As ≤ 1: the plain blend, Cs·As + Cd·(1 − As) (the rest discarded);
//! 1. As > 1: min(As·Cs, 1) − (As − 1)·Cd, a subtracting blend (never
//!    below 0: As − 1 ≤ 1 and min(As·Cs, 1) − Cd·(As − 1) ≥ 1 − Cd ≥ 0
//!    where As·Cs passes 1);
//! 2. As > 1: plus what As·Cs had past 1, added.
//!
//! In the frame's 8-bit values, as the HUD camera composites them
//! (`crate::render::gs::gs_compositing`), the sum is the GS's held to
//! 0–255 (COLCLAMP) but for its truncations.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dKey, Material2dPlugin};

pub struct HudCarryPlugin;

impl Plugin for HudCarryPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "hud_carry.wgsl");
        app.add_plugins(Material2dPlugin::<HudCarryMaterial>::default());
    }
}

/// One pass of a quad past alpha 1 (see the module).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(CarryKey)]
pub struct HudCarryMaterial {
    /// The quad's colour, straight sRGB (the GS's, 1 its 0x80), its alpha
    /// as given (past 1).
    #[uniform(0)]
    pub colour: Vec4,
    /// x: the pass (0, 1, 2).
    #[uniform(3)]
    pub pass: UVec4,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Option<Handle<Image>>,
}

/// What specialises a pass's pipeline: its blend.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CarryKey {
    pass: u32,
}

impl From<&HudCarryMaterial> for CarryKey {
    fn from(m: &HudCarryMaterial) -> Self {
        CarryKey { pass: m.pass.x }
    }
}

impl Material2d for HudCarryMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/ui/hud_carry.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }

    fn specialize(descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, key: Material2dKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        let Some(target) = descriptor.fragment.as_mut().and_then(|f| f.targets.first_mut()).and_then(|t| t.as_mut()) else { return Ok(()) };
        // The frame's alpha kept.
        let keep = BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
        let color = match key.bind_group_data.pass {
            0 => BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add },
            // The shader's alpha is As − 1.
            1 => BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::SrcAlpha, operation: BlendOperation::Subtract },
            _ => BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
        };
        target.blend = Some(BlendState { color, alpha: keep });
        Ok(())
    }
}

/// A quad's mesh: top-left at the origin, `size` across and down (the HUD's
/// space, y up), its texture's rectangle `uv` (left, top, right, bottom as
/// fractions; reversed when drawn flipped).
pub fn quad_mesh(size: [f32; 2], uv: [f32; 4]) -> Mesh {
    let [w, h] = size;
    let [u0, v0, u1, v1] = uv;
    let pos = vec![[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, -h, 0.0], [0.0, 0.0, 0.0], [w, -h, 0.0], [0.0, -h, 0.0]];
    let tex = vec![[u0, v0], [u1, v0], [u1, v1], [u0, v0], [u1, v1], [u0, v1]];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos).with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, tex)
}
