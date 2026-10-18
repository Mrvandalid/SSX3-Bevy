// The `crisp-ui` mod's runs (`mods/crisp_ui.rs`): text through a glyph's
// distance field (0.5 on the edge, `params.y` 1), or the vertex colour alone
// (the traced pictures and the button glyphs, `params.y` 0). The edge's
// blend is `params.x` screen pixels wide, from the field's own change
// across a pixel, so it is as sharp at any size.

#import bevy_sprite::{
    mesh2d_vertex_output::VertexOutput,
    mesh2d_view_bindings::view,
}

#ifdef TONEMAP_IN_SHADER
#import bevy_core_pipeline::tonemapping
#endif
#ifdef SRGB_OUTPUT
#import bevy_render::color_operations::linear_to_srgb
#endif
#ifdef OKLAB_OUTPUT
#import bevy_render::color_operations::linear_rgb_to_oklab
#endif

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var field: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var field_sampler: sampler;

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    var c = vec4<f32>(1.0);
#ifdef VERTEX_COLORS
    c = mesh.color;
#endif
    // Sampled outside the branch (uniform control flow for the derivative).
    let d = textureSample(field, field_sampler, mesh.uv).r;
    let w = max(fwidth(d), 1e-4) * max(params.x, 0.05);
    if params.y > 0.5 {
        c = vec4<f32>(c.rgb, c.a * clamp((d - 0.5) / w + 0.5, 0.0, 1.0));
    }
#ifdef TONEMAP_IN_SHADER
    c = tonemapping::tone_mapping(c, view.color_grading);
#endif
#ifdef SRGB_OUTPUT
    c = vec4<f32>(linear_to_srgb(c.rgb), c.a);
#endif
#ifdef OKLAB_OUTPUT
    c = vec4<f32>(linear_rgb_to_oklab(c.rgb), c.a);
#endif
    return c;
}
