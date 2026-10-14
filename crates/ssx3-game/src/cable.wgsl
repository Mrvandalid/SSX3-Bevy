// A cable's line (`cable.rs`): each piece of the GS's line strip as a quad
// one pixel of the game's 448-line frame wide. Each vertex is at its end of
// the piece (the position), the other end in its normal, its side (-1 or 1)
// in its first texture coordinate; the quad's half width is half a line of
// the picture's height, in normalised device coordinates 1/448, the same
// across the screen as up it.

#import bevy_pbr::{mesh_functions, forward_io::{Vertex, VertexOutput}, view_transformations::position_world_to_clip}
#import bevy_pbr::mesh_view_bindings::view

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    let here = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0)).xyz;
    let there = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.normal, 1.0)).xyz;
    var a = position_world_to_clip(here);
    let b = position_world_to_clip(there);
    // The screen's width over its height: x in pixels as y.
    let aspect = view.viewport.z / max(view.viewport.w, 1.0);
    let wa = max(a.w, 1e-4);
    let wb = max(b.w, 1e-4);
    let d = (b.xy / wb - a.xy / wa) * vec2<f32>(aspect, 1.0);
    var n = vec2<f32>(0.0);
    if (dot(d, d) > 0.0) {
        n = normalize(vec2<f32>(-d.y, d.x));
    }
#ifdef VERTEX_UVS_A
    let side = vertex.uv.x;
#else
    let side = 1.0;
#endif
    let offset = n * side / 448.0 / vec2<f32>(aspect, 1.0);
    a = vec4<f32>(a.xy + offset * a.w, a.zw);
    out.position = a;
    out.world_position = vec4<f32>(here, 1.0);
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
#ifdef VERTEX_UVS_A
    out.uv = vertex.uv;
#endif
#ifdef VERTEX_OUTPUT_INSTANCE_INDEX
    out.instance_index = vertex.instance_index;
#endif
    return out;
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> colour: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(colour.rgb, 1.0);
}
