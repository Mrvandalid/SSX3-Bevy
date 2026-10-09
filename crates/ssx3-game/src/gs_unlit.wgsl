// A particle's quad (`gs.rs`, `UnlitMaterial`): its texture (sRGB) times the
// vertex colour in linear light, as Bevy's unlit material drew it, written
// as the frame's 8-bit value so that it blends in the GS's values.

#import bevy_pbr::forward_io::VertexOutput

struct UnlitParams {
    // x: 1 added (Cs * As + Cd), else blended.
    additive: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> params: UnlitParams;

// Linear light as the 8-bit value the display shows.
fn to_gs(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var c = textureSample(base_texture, base_sampler, in.uv);
#ifdef VERTEX_COLORS
    c = c * in.color;
#endif
    let rgb = to_gs(clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    // Added: Bevy's additive blend is the premultiplied one (Cs + Cd ×
    // (1 − As)), so the alpha goes out as 0.
    if params.additive.x != 0u {
        return vec4<f32>(rgb * c.a, 0.0);
    }
    return vec4<f32>(rgb, c.a);
}
