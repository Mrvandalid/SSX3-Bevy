// A world model's mesh: its texture MODULATEd by the vertex colour, under the
// material's alpha test and blend (`gs.rs`, `ModelMaterial`; docs/code/render.md,
// "Models"). The colour is the instance's own, or on a lit instance the light
// routine's quadratic in the normal.

#import bevy_pbr::{mesh_functions, view_transformations::{position_world_to_clip, position_world_to_view}}

struct ModelParams {
    uv_offset: vec2<f32>,
    aref: f32,
    lit: u32,
    clamp: vec4<u32>,
    light: array<vec4<f32>, 10>,
    // The viewer's switch (`passes.rs`): x 1 hides the model.
    off: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: ModelParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
#ifdef VERTEX_NORMALS
    @location(1) normal: vec3<f32>,
#endif
#ifdef VERTEX_UVS_A
    @location(2) uv: vec2<f32>,
#endif
#ifdef VERTEX_COLORS
    @location(5) color: vec4<f32>,
#endif
}

struct ModelVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // The GS's vertex colour, 0-255 a channel: Gouraud, linear on the screen.
    @location(1) @interpolate(linear) color: vec4<f32>,
    // The depth (cm), for the mipmap level.
    @location(2) depth: f32,
}

// The kind-3 program's light routine (VU pair 279, the set scaled by 128 by
// routine 1070): c0 + c1 x² + c2 y² + c3 z² + c4 xy + c5 zx + c6 yz + c7 x +
// c8 y + c9 z, in that order, clamped to 0-255 and truncated; alpha 128.
fn light(n: vec3<f32>) -> vec4<f32> {
    let t = array<f32, 10>(1.0, n.x * n.x, n.y * n.y, n.z * n.z, n.x * n.y, n.z * n.x, n.y * n.z, n.x, n.y, n.z);
    var sum = vec3<f32>(0.0);
    for (var k = 0u; k < 10u; k++) {
        sum = sum + params.light[k].rgb * 128.0 * t[k];
    }
    return vec4<f32>(trunc(clamp(sum, vec3<f32>(0.0), vec3<f32>(255.0))), 128.0);
}

@vertex
fn vertex(vertex: Vertex) -> ModelVertexOutput {
    var out: ModelVertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.position = position_world_to_clip(world.xyz);
    out.depth = -position_world_to_view(world.xyz).z * 100.0;
#ifdef SKY
    // The sky at the far plane (reversed depth: 0), drawn only where the
    // depth is still cleared (`gs.rs`, `SkyMaterial`).
    out.position.z = 0.0;
#endif
#ifdef VERTEX_UVS_A
    out.uv = vertex.uv;
#endif
    out.color = vec4<f32>(128.0);
#ifdef VERTEX_COLORS
    out.color = round(vertex.color * 255.0);
#endif
#ifdef VERTEX_NORMALS
    if (params.lit != 0u) {
        // The normal turned by the instance's rotation, without its scale (the
        // 3 x 3 at VU 25-27), in game axes: Bevy's (x, y, z) is the game's
        // (x, z, -y).
        let m = mat3x3<f32>(world_from_local[0].xyz, world_from_local[1].xyz, world_from_local[2].xyz);
        let n = m * vertex.normal / length(world_from_local[0].xyz);
        out.color = light(vec3<f32>(n.x, -n.z, n.y));
    }
#endif
    return out;
}

// The GS's mipmap level for a pixel `depth` cm away (TEX1 as `tex_register`
// `0x366F08` builds it for a texture with levels: LCM 0, L 0, K -0xB9 / 16,
// MMIN 5, trilinear): log2(1/Q) + K, Q the perspective divisor 1/w, w the
// depth; held to the texture's levels.
fn gs_lod(depth: f32, levels: u32) -> f32 {
    return clamp(log2(max(depth, 1.0)) - 11.5625, 0.0, f32(levels - 1u));
}

// The 8-bit value the frame buffer would hold, as linear light for Bevy's
// sRGB target (which encodes it back to the same value).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: ModelVertexOutput) -> @location(0) vec4<f32> {
    if params.off.x != 0u {
        discard;
    }
    var uv = in.uv + params.uv_offset;
    // CLAMP_1: a clamped axis keeps its taps inside the texture.
    let lod = gs_lod(in.depth, textureNumLevels(base_texture));
    let half = 0.5 / vec2<f32>(textureDimensions(base_texture, u32(ceil(lod))));
    uv = select(uv, clamp(uv, half, 1.0 - half), params.clamp.xy != vec2<u32>(0u));
    let t = round(textureSampleLevel(base_texture, base_sampler, uv, lod) * 255.0);
    let c = in.color;
    // MODULATE: (T * C) >> 7 per channel, at most 255.
    let rgb = min(floor(t.rgb * c.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * c.a / 128.0), 255.0);
    // ATST GREATER: a pixel passes where the alpha is above the reference.
    // One failing is drawn all the same, only without its depth (AFAIL
    // FB_ONLY): the mesh's first draw keeps the passing pixels, writing their
    // depth, its second (FB_ONLY, `gs.rs`, `fb_only_pipeline`) the failing
    // ones, without; of those, one of alpha 0 would leave the pixel as it
    // was (mode 5 at As 0 is Cd), so it is skipped. The sky writes no depth,
    // so it draws every pixel.
#ifdef FB_ONLY
    if (a > params.aref || a == 0.0) {
        discard;
    }
#else
#ifndef SKY
    if (params.aref >= 0.0 && a <= params.aref) {
        discard;
    }
#endif
#endif
    // Blending reads alpha 0x80 as 1.0.
    return vec4<f32>(to_linear(rgb / 255.0), a / 128.0);
}
