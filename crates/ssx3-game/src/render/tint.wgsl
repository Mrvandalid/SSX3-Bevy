// The screen tint (`tint.rs`; docs/code/render.md, "Full-screen passes"):
// tint_apply's MODULATE, pixel * colour >> 7 held to 255, then its sprites'
// Cs * As >> 7 + Cd with As 0x80, + colour held to 255.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Tint {
    multiply: vec4<f32>,
    add: vec4<f32>,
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
@group(0) @binding(1) var<uniform> tint: Tint;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let c = textureLoad(screen_texture, vec2<i32>(in.position.xy), 0);
    if (outside_view(in.position.xy, tint.rect)) {
        return c;
    }
    let pixel = round(clamp((c.rgb), vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0);
    let modulated = min(floor(pixel * tint.multiply.rgb / 128.0), vec3<f32>(255.0));
    let out = min(modulated + tint.add.rgb, vec3<f32>(255.0));
    return vec4<f32>((out / 255.0), c.a);
}
