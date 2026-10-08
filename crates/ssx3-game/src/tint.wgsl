// The screen tint (`tint.rs`; docs/code/render.md, "Full-screen passes"):
// tint_apply's MODULATE, pixel * colour >> 7 held to 255, then its sprites'
// Cs * As >> 7 + Cd with As 0x80, + colour held to 255.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Tint {
    multiply: vec4<f32>,
    add: vec4<f32>,
    enabled: u32,
    pad: vec3<u32>,
}

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> tint: Tint;

// The 8-bit value the frame buffer would hold, and back (`gs.rs`).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn to_gs(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let c = textureLoad(screen_texture, vec2<i32>(in.position.xy), 0);
    let pixel = round(clamp(to_gs(c.rgb), vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0);
    let modulated = min(floor(pixel * tint.multiply.rgb / 128.0), vec3<f32>(255.0));
    let out = min(modulated + tint.add.rgb, vec3<f32>(255.0));
    return vec4<f32>(to_linear(out / 255.0), c.a);
}
