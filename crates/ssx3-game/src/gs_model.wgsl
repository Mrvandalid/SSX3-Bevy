// A world model's mesh: its texture MODULATEd by the vertex colour, under the
// material's alpha test and blend (`gs.rs`, `ModelMaterial`; docs/code/render.md,
// "Models").

#import bevy_pbr::forward_io::VertexOutput

struct ModelParams {
    uv_offset: vec2<f32>,
    aref: f32,
    pad: f32,
    clamp: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: ModelParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;

// The 8-bit value the frame buffer would hold, as linear light for Bevy's
// sRGB target (which encodes it back to the same value).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var uv = in.uv + params.uv_offset;
    // CLAMP_1: a clamped axis keeps its taps inside the texture.
    let half = 0.5 / vec2<f32>(textureDimensions(base_texture));
    uv = select(uv, clamp(uv, half, 1.0 - half), params.clamp.xy != vec2<u32>(0u));
    let t = round(textureSample(base_texture, base_sampler, uv) * 255.0);
#ifdef VERTEX_COLORS
    let c = round(in.color * 255.0);
#else
    let c = vec4<f32>(128.0);
#endif
    // MODULATE: (T * C) >> 7 per channel, at most 255.
    let rgb = min(floor(t.rgb * c.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * c.a / 128.0), 255.0);
    // ATST GREATER: kept only where the alpha is above the reference.
    if (params.aref >= 0.0 && a <= params.aref) {
        discard;
    }
    // Blending reads alpha 0x80 as 1.0.
    return vec4<f32>(to_linear(rgb / 255.0), a / 128.0);
}
