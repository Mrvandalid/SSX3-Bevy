// The falling snow (`snow.rs`; docs/code/effects.md, "Snowfall"): the
// kind-5 routine's sprites, half a side the flake's half-size at its depth
// through the projection's x and y scales, kind 0's dropped unless the
// centre lies in the clip volume (CLIPw); sfal MODULATEd by the flake's
// colour (texel * colour >> 7), drawn where the flake is nearer than the
// scene (ZTST GREATER, no Z write) and blended (Cs - Cd) * As + Cd.

struct View {
    clip_from_world: mat4x4<f32>,
    // The projection's x and y scales.
    scale: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var flake_texture: texture_2d<f32>;
@group(1) @binding(1) var flake_sampler: sampler;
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
    @location(5) clipped: f32,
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
    let w = abs(clip.w);
    if (v.clipped != 0.0 && (abs(clip.x) > w || abs(clip.y) > w || clip.z < 0.0 || clip.z > clip.w)) {
        // Outside: every corner beyond the clip volume.
        out.position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    // The routine's scale x half / w on the screen: in clip space, the
    // scale x half.
    clip = vec4<f32>(clip.xy + v.corner * view.scale.xy * v.half, clip.zw);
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
    let t = round(textureSample(flake_texture, flake_sampler, in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.rgba.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.rgba.a / 128.0), 255.0);
    return vec4<f32>(to_linear(rgb / 255.0), a / 128.0);
}
