// The depth fog (`fog.rs`; docs/code/render.md, "Full-screen passes"):
// fog_apply's blend, ((Cd - Cs) * As >> 7) + Cs held to 0-255, where the
// game's Z for the pixel's depth lies below 0xFFFF; As the CLUT entry Z >> 8.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Fog {
    colour: vec4<f32>,
    m22: f32,
    m32: f32,
    near: f32,
    far: f32,
    finite: u32,
    enabled: u32,
    pad: vec2<u32>,
    alpha: array<vec4<u32>, 64>,
}

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
#ifdef MULTISAMPLED
@group(0) @binding(1) var depth_texture: texture_depth_multisampled_2d;
#else
@group(0) @binding(1) var depth_texture: texture_depth_2d;
#endif
@group(0) @binding(2) var<uniform> fog: Fog;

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
    let xy = vec2<i32>(in.position.xy);
    let c = textureLoad(screen_texture, xy, 0);
    let depth = textureLoad(depth_texture, xy, 0);
    // The view distance (cm): reversed depth, 1 at the near plane, 0 at the
    // far one (or at infinity).
    var d: f32;
    if (fog.finite != 0u) {
        d = fog.far / (depth * (fog.far - fog.near) / fog.near + 1.0);
    } else {
        d = fog.near / depth;
    }
    // The game's Z there; the fog quad (Z 0xFFFF, ZTST GREATER) only covers
    // what lies behind it.
    let z = floor(fog.m22 + fog.m32 / d);
    if (z >= 65535.0) {
        return c;
    }
    let i = u32(max(z, 0.0)) >> 8u;
    let a = f32(fog.alpha[i >> 2u][i & 3u]);
    let pixel = round(to_gs(c.rgb) * 255.0);
    let out = clamp(floor((pixel - fog.colour.rgb) * a / 128.0) + fog.colour.rgb, vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>(to_linear(out / 255.0), c.a);
}
