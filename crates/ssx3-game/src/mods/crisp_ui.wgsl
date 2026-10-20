// The `crisp-ui` mod's runs (`mods/crisp_ui.rs`): text through a glyph's
// distance field (0.5 on the edge, `params.y` 1), or the vertex colour alone
// (the traced pictures and the button glyphs, `params.y` 0). The edge's
// blend is `params.x` screen pixels wide, from the field's own change
// across a pixel, so it is as sharp at any size.
//
// A picture of characters (`params.w` 1 or 2) is two-tone: its fill (the
// vertex colours) from the field's red, within its outline (`edge_colour`'s
// colour) from the same field `params.z` further out (1: a vector face's
// letters) or from the field's green (2: the picture's own traced ink).

#import bevy_sprite::{
    mesh2d_functions as mesh_functions,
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
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var<uniform> tint: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var<uniform> place_x: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var<uniform> place_y: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var<uniform> edge_colour: vec4<f32>;

// The runs' meshes (places, the field's coordinates, colours).
struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
};

// A piece's mesh is placed by its material (an affine map: a picture that
// moves, turns or fades keeps its mesh); a run's is in place (the identity).
@vertex
fn vertex(v: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let p = vec3<f32>(v.position.xy, 1.0);
    let local = vec4<f32>(dot(place_x.xyz, p), dot(place_y.xyz, p), v.position.z, 1.0);
    let world_from_local = mesh_functions::get_world_from_local(v.instance_index);
    out.world_position = mesh_functions::mesh2d_position_local_to_world(world_from_local, local);
    out.position = mesh_functions::mesh2d_position_world_to_clip(out.world_position);
    out.world_normal = vec3<f32>(0.0, 0.0, 1.0);
    out.uv = v.uv;
#ifdef VERTEX_COLORS
    out.color = v.color;
#endif
    return out;
}

// sRGB to linear (as Bevy's `Color::to_linear`).
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    var c = vec4<f32>(1.0);
#ifdef VERTEX_COLORS
    c = mesh.color;
#endif
    // The colours are the GS's (straight sRGB): × the tint there, then
    // linear, as the sprites' sRGB colours are.
    c = c * tint;
    c = vec4<f32>(srgb_to_linear(c.rgb), c.a);
    // Sampled outside the branch (uniform control flow for the derivative).
    let s = textureSample(field, field_sampler, mesh.uv);
    let d = s.r;
    let w = max(fwidth(d), 1e-4) * max(params.x, 0.05);
    let o = select(d, s.g, params.w > 1.5) + params.z;
    let wo = max(fwidth(o), 1e-4) * max(params.x, 0.05);
    if params.w > 0.5 {
        let fa = clamp((d - 0.5) / w + 0.5, 0.0, 1.0);
        let oa = max(clamp((o - 0.5) / wo + 0.5, 0.0, 1.0), fa);
        let oc = edge_colour * tint;
        let ol = vec4<f32>(srgb_to_linear(clamp(oc.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), oc.a);
        c = vec4<f32>(mix(ol.rgb, c.rgb, fa), oa * mix(ol.a, c.a, fa));
    } else if params.y > 0.5 {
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
