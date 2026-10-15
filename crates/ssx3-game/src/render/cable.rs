//! The cables' lines (a MultiSplineModifier's `spline_draw`, `0x344EF8`):
//! the GS draws each segment as a line strip of 10 points (`gfx_draw_cubic`,
//! `0x381A50`), one pixel wide in the game's 448-line frame. The port draws
//! each piece of the strip as a quad that wide on the screen, so a cable is
//! as thick against the picture at any window size.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

pub struct CablePlugin;

impl Plugin for CablePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "cable.wgsl");
        app.add_plugins(MaterialPlugin::<CableMaterial>::default());
    }
}

/// A cable's colour: RGBAQ's R, G, B, the GS's 8-bit values (0x80 is not
/// full), written to the frame as they are.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct CableMaterial {
    #[uniform(0)]
    pub colour: Vec4,
}

impl Material for CableMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://ssx3_game/render/cable.wgsl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://ssx3_game/render/cable.wgsl".into()
    }

    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// A line strip's quads: for each piece from `a` to `b` four vertices, each
/// at its end (the position) with the other end in its normal and its side
/// of the line (−1 or 1) in its first texture coordinate.
pub fn strip_mesh(strips: &[Vec<[f32; 3]>]) -> Option<Mesh> {
    let (mut pos, mut other, mut side, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for strip in strips {
        for w in strip.windows(2) {
            let base = pos.len() as u32;
            for (at, to) in [(w[0], w[1]), (w[1], w[0])] {
                for s in [-1.0f32, 1.0] {
                    pos.push(at);
                    other.push(to);
                    side.push([s, 0.0]);
                }
            }
            // The far end's normal turns the other way, so its −1 is the
            // near end's 1: the corners go round as 0, 1, 2, 3.
            idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    if idx.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, other);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, side);
    mesh.insert_indices(Indices::U32(idx));
    Some(mesh)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_strip_of_three_points_makes_two_quads() {
        let m = super::strip_mesh(&[vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]]).unwrap();
        assert_eq!(m.count_vertices(), 8);
        assert_eq!(m.indices().unwrap().len(), 12);
        assert!(super::strip_mesh(&[vec![[0.0; 3]]]).is_none());
    }
}
