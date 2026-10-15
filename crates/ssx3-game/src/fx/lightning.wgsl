// The lightning's flash (`lightning.rs`; docs/code/render.md, "Lightning"):
// a quad of the flash's colour and alpha blended with ALPHA_1 mode 5,
// (Cs - Cd) * As >> 7 + Cd, held to 0-255, on the frame's 8-bit values.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Flash {
    colour: vec4<f32>,
    enabled: u32,
    pad: vec3<u32>,
    rect: vec4<f32>,
}

// In split screen the pass is the view's alone: its pixels outside the
// view's rectangle (x0, y0, x1, y1) pass through (`crate::views`).
fn outside_view(p: vec2<f32>, r: vec4<f32>) -> bool {
    return p.x < r.x || p.y < r.y || p.x >= r.z || p.y >= r.w;
}


@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var<uniform> flash: Flash;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let c = textureLoad(screen_texture, vec2<i32>(in.position.xy), 0);
    if (outside_view(in.position.xy, flash.rect)) {
        return c;
    }
    let pixel = round(clamp((c.rgb), vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0);
    let out = clamp(floor((flash.colour.rgb - pixel) * flash.colour.a / 128.0) + pixel, vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>((out / 255.0), c.a);
}
