// A terrain patch's two GS passes (`gs.rs`, `TerrainMaterial`; docs/code/render.md,
// "Terrain lighting"): the texture, then the lightmap blended (Cd - Cs) * As.

#import bevy_pbr::forward_io::VertexOutput

struct TerrainParams {
    clamp: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: TerrainParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var lightmap: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var lightmap_sampler: sampler;

// The 8-bit value the frame buffer would hold, as linear light for Bevy's
// sRGB target (which encodes it back to the same value).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // CLAMP_1: a clamped axis keeps its taps inside the texture.
    let size = vec2<f32>(textureDimensions(base_texture));
    let half = 0.5 / size;
    let clamped = clamp(in.uv, half, 1.0 - half);
    let uv = select(in.uv, clamped, params.clamp.xy != vec2<u32>(0u));
    let t = round(textureSample(base_texture, base_sampler, uv) * 255.0);
    // CLAMP_2: the lightmap is clamped both ways.
    let lm_half = 0.5 / vec2<f32>(textureDimensions(lightmap));
    let l = round(textureSample(lightmap, lightmap_sampler, clamp(in.uv_b, lm_half, 1.0 - lm_half)) * 255.0);
    // Pass 1: MODULATE by 0x80 (t * 0x80 >> 7 = t), written as is.
    // Pass 2: ((Cd - Cs) * As >> 7), clamped to 0..255 (COLCLAMP 1).
    let c = clamp(floor((t.rgb - l.rgb) * l.a / 128.0), vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>(to_linear(c / 255.0), 1.0);
}
