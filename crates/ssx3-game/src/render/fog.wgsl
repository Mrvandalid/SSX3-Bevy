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
    every_sample: u32,
    pad: u32,
    rect: vec4<f32>,
    alpha: array<vec4<u32>, 64>,
}

// In split screen the pass is the view's alone: its pixels outside the
// view's rectangle (x0, y0, x1, y1) pass through (`crate::views`).
fn outside_view(p: vec2<f32>, r: vec4<f32>) -> bool {
    return p.x < r.x || p.y < r.y || p.x >= r.z || p.y >= r.w;
}


@group(0) @binding(0) var screen_texture: texture_2d<f32>;
#ifdef MULTISAMPLED
@group(0) @binding(1) var depth_texture: texture_depth_multisampled_2d;
#else
@group(0) @binding(1) var depth_texture: texture_depth_2d;
#endif
@group(0) @binding(2) var<uniform> fog: Fog;

// A sample (0-255) fogged by its depth, as `fragment` fogs a pixel (the
// `clean-edges` mod's).
fn fogged(pixel: vec3<f32>, depth: f32) -> vec3<f32> {
    var d: f32;
    if (fog.finite != 0u) {
        d = fog.far / (depth * (fog.far - fog.near) / fog.near + 1.0);
    } else {
        d = fog.near / depth;
    }
    let z = floor(fog.m22 + fog.m32 / d);
    if (z >= 65535.0) {
        return pixel;
    }
    let i = u32(max(z, 0.0)) >> 8u;
    let a = f32(fog.alpha[i >> 2u][i & 3u]);
    return clamp(floor((pixel - fog.colour.rgb) * a / 128.0) + fog.colour.rgb, vec3<f32>(0.0), vec3<f32>(255.0));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let xy = vec2<i32>(in.position.xy);
    let c = textureLoad(screen_texture, xy, 0);
    if (outside_view(in.position.xy, fog.rect)) {
        return c;
    }
#ifdef MULTISAMPLED
    if (fog.every_sample != 0u) {
        // The `clean-edges` mod: each sample fogged by its own depth, the
        // pixel their mean (the resolved colour standing for each's).
        let n = textureNumSamples(depth_texture);
        let p = round(c.rgb * 255.0);
        var sum = vec3<f32>(0.0);
        for (var s = 0u; s < n; s++) {
            sum += fogged(p, textureLoad(depth_texture, xy, i32(s)));
        }
        return vec4<f32>(sum / f32(n) / 255.0, c.a);
    }
#endif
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
    let pixel = round((c.rgb) * 255.0);
    let out = clamp(floor((pixel - fog.colour.rgb) * a / 128.0) + fog.colour.rgb, vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>((out / 255.0), c.a);
}
