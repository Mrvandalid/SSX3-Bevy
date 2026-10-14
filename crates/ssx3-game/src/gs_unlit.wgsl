// A script sprite (`gs.rs`, `UnlitMaterial`): the particle clouds, halos and
// the crowds' flashes as the GS draws them. The texture's raw bytes
// MODULATEd by the vertex colour (1.0 being 0x80): (T * C) >> 7 per
// channel, alpha too, at most 255; then the blend: 0 and 2 give Cs * As >> 7
// to add to the frame or take off it (ALPHA modes 7 and 9), 1 blends by
// As / 0x80 (mode 5), premultiplied: past 1 the blend carries past the
// source, Cs x As - Cd x (As - 1), which the carry's draw makes from a copy
// of the frame (CARRY, `UnlitMaterial::carry`, `gs_frame.rs`); the first
// draw leaves such a pixel as it was.
//
// Each sprite faces the view drawing it, that view's camera as this frame
// draws it (`gs.rs`, `sprite_corner`): each vertex the sprite's centre, its
// normal the corner's offset along the view's right and up and its cap.

#import bevy_pbr::{mesh_functions, forward_io::{Vertex, VertexOutput}, view_transformations::position_world_to_clip}
#import bevy_pbr::mesh_view_bindings::{view, view_transmission_texture}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    let centre = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0)).xyz;
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let forward = -view.world_from_view[2].xyz;
    var offset = vertex.normal.xy;
    let cap = vertex.normal.z;
    if (cap >= 0.0) {
        // The VU caps a sprite at 64 pixels from its centre each way: a
        // quarter of the 512-pixel frame's half width and half height, in
        // metres at the centre's depth.
        let depth = max(dot(centre - view.world_position, forward), 0.0);
        let limit = depth * 0.25 * cap / vec2<f32>(view.clip_from_view[0][0], view.clip_from_view[1][1]);
        offset = sign(offset) * min(abs(offset), limit);
    }
    let world = centre + right * offset.x + up * offset.y;
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = -forward;
#ifdef VERTEX_UVS_A
    out.uv = vertex.uv;
#endif
#ifdef VERTEX_UVS_B
    out.uv_b = vertex.uv_b;
#endif
#ifdef VERTEX_COLORS
    out.color = vertex.color;
#endif
#ifdef VERTEX_OUTPUT_INSTANCE_INDEX
    out.instance_index = vertex.instance_index;
#endif
#ifdef VISIBILITY_RANGE_DITHER
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex.instance_index, world_from_local[3]);
#endif
    return out;
}

struct UnlitParams {
    // x: the blend (0 added, 1 blended, 2 taken off).
    blend: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> params: UnlitParams;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = round(textureSample(base_texture, base_sampler, in.uv) * 255.0);
    var c = vec4<f32>(128.0);
#ifdef VERTEX_COLORS
    // The vertex colour's bytes, truncated and held to 0-255.
    c = floor(clamp(in.color * 128.0, vec4<f32>(0.0), vec4<f32>(255.0)));
#endif
    let m = min(floor(t * c / 128.0), vec4<f32>(255.0));
    if params.blend.x == 1u {
        let f = m.a / 128.0;
#ifdef CARRY
        if (f <= 1.0) {
            discard;
        }
        // The GS's blend on the frame's integers: (Cs - Cd) x As >> 7 + Cd,
        // floored, held to 0-255.
        let cd = round(textureLoad(view_transmission_texture, vec2<i32>(floor(in.position.xy)), 0).rgb * 255.0);
        let cv = clamp(cd + floor((m.rgb - cd) * m.a / 128.0), vec3<f32>(0.0), vec3<f32>(255.0));
        return vec4<f32>(cv / 255.0, 1.0);
#else
        if (f > 1.0) {
            return vec4<f32>(0.0);
        }
        return vec4<f32>(m.rgb / 255.0 * f, f);
#endif
    }
    return vec4<f32>(min(floor(m.rgb * m.a / 128.0), vec3<f32>(255.0)) / 255.0, 0.0);
}
