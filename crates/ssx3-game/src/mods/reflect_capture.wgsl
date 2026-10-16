// The `reflections` mod's capture (`reflections.rs`): the main view's
// picture after the depth fog, at the capture's size, with the view depth
// (metres) in alpha, 65000 where no depth was written (the sky).

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Capture {
    // The view's viewport on the target (x, y, width, height; pixels).
    rect: vec4<f32>,
    // The target's size (pixels).
    target_size: vec4<f32>,
    // View space from clip space.
    view_from_clip: mat4x4<f32>,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var picture_sampler: sampler;
#ifdef MULTISAMPLED
@group(0) @binding(2) var depth_texture: texture_depth_multisampled_2d;
#else
@group(0) @binding(2) var depth_texture: texture_depth_2d;
#endif
@group(0) @binding(3) var<uniform> capture: Capture;

@fragment
fn capture_scene(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let p = capture.rect.xy + in.uv * capture.rect.zw;
    let colour = textureSampleLevel(picture, picture_sampler, p / capture.target_size.xy, 0.0).rgb;
    let texel = vec2<i32>(clamp(floor(p), vec2<f32>(0.0), capture.target_size.xy - 1.0));
    let d = textureLoad(depth_texture, texel, 0);
    var depth = 65000.0;
    if d > 0.0 {
        let ndc = vec4<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0, d, 1.0);
        let v = capture.view_from_clip * ndc;
        depth = min(-v.z / v.w, 65000.0);
    }
    return vec4<f32>(colour, depth);
}
