// The lightning's flash (`lightning.rs`; docs/code/render.md, "Lightning"):
// a quad of the flash's colour and alpha blended with ALPHA_1 mode 5,
// (Cs - Cd) * As >> 7 + Cd, held to 0-255, on the frame's 8-bit values.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Flash {
    colour: vec4<f32>,
    enabled: u32,
    pad: vec3<u32>,
}

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> flash: Flash;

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
    let out = clamp(floor((flash.colour.rgb - pixel) * flash.colour.a / 128.0) + pixel, vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>(to_linear(out / 255.0), c.a);
}
