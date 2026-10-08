// The game's layer-7 sprites (`spray.rs`; docs/code/effects.md, "Snow
// spray", "Sparks, grind flashes and board dust"): half a side the
// particle's size at its depth through the projection's x and y scales, at
// most its routine's bound (routine 320: 128 of the 512-pixel frame's
// pixels, routine 0: 64, `renderer_sprite`: none); the texture MODULATEd by
// the particle's colour (texel * colour >> 7), drawn where the sprite is
// nearer than the scene (ZTST GREATER, no Z write) and blended
// (Cs - Cd) * As + Cd, or with ADDITIVE Cs * As + Cd.

struct View {
    clip_from_world: mat4x4<f32>,
    // The projection's x and y scales.
    scale: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var spray_texture: texture_2d<f32>;
@group(1) @binding(1) var spray_sampler: sampler;
#ifdef MULTISAMPLED
@group(1) @binding(2) var depth_texture: texture_depth_multisampled_2d;
#else
@group(1) @binding(2) var depth_texture: texture_depth_2d;
#endif

struct Vertex {
    @location(0) centre: vec3<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) rgba: vec4<f32>,
    @location(4) half: f32,
    // The bound on half the side (NDC).
    @location(5) cap: f32,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) rgba: vec4<f32>,
}

// The 8-bit value the frame buffer would hold, back to linear (`gs.rs`).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    var clip = view.clip_from_world * vec4<f32>(v.centre, 1.0);
    // The routine's |scale x size / w| on the screen, held to the bound.
    let half = min(abs(view.scale.xy * v.half / clip.w), vec2<f32>(v.cap));
    clip = vec4<f32>(clip.xy + v.corner * half * clip.w, clip.zw);
    out.position = clip;
    out.uv = v.uv;
    out.rgba = v.rgba;
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let scene = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);
    if (in.position.z <= scene) {
        discard;
    }
    let t = round(textureSample(spray_texture, spray_sampler, in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.rgba.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.rgba.a / 128.0), 255.0);
#ifdef ADDITIVE
    // Cs * As (As 128 for 1.0, up to 255), added to the frame.
    return vec4<f32>(to_linear(min(floor(rgb * a / 128.0), vec3<f32>(255.0)) / 255.0), 0.0);
#else
    return vec4<f32>(to_linear(rgb / 255.0), a / 128.0);
#endif
}
