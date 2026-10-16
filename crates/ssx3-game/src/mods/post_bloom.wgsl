// The `bloom` mod (`mods/post.rs`, docs/mods.md): the picture above a
// threshold and above its surroundings' brightness (the 16 x 16 pixels'
// mean, `mean`) by a margin, down a chain of halved levels (13 taps), back up with a tent,
// and laid over the picture. The picture holds the GS's sRGB-encoded bytes;
// the levels hold linear light.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Post {
    // intensity × the levels' norm, threshold, additive, levels
    bloom: vec4<f32>,
    ao: vec4<f32>,
    // each coarser level's share, the local contrast's margin
    bloom_scale: vec4<f32>,
    rect: vec4<f32>,
    view_from_clip: mat4x4<f32>,
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn to_encoded(c: vec3<f32>) -> vec3<f32> {
    return pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

fn outside_view(p: vec2<f32>, r: vec4<f32>) -> bool {
    return p.x < r.x || p.y < r.y || p.x >= r.z || p.y >= r.w;
}

#ifdef COMPOSITE
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var level0: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> post: Post;
#else
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> post: Post;
// The picture's brightness averaged over 16 x 16 pixels (`mean`).
@group(0) @binding(3) var mean_texture: texture_2d<f32>;
#endif

#ifndef COMPOSITE
fn brightness(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// A picture's texel as far as it is above the threshold and above its
// surroundings by the margin, by its encoded brightness: none at that floor,
// all of it a threshold's span above.
fn bright(c: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let l = brightness(c);
    let t = post.bloom.y;
    var floor_ = t;
    if (post.bloom_scale.y > 0.0) {
        floor_ = max(t, textureSampleLevel(mean_texture, linear_sampler, uv, 0.0).r + post.bloom_scale.y);
    }
    let k = clamp((l - floor_) / max(1.0 - t, 1e-3), 0.0, 1.0);
    return to_linear(c) * k;
}

fn tap(uv: vec2<f32>, first: bool) -> vec3<f32> {
    let c = textureSampleLevel(source, linear_sampler, uv, 0.0).rgb;
    if (first) {
        return bright(c, uv);
    }
    return c;
}

// The picture's brightness over the 16 x 16 pixels a texel covers: 8 x 8
// bilinear taps, each the mean of 2 x 2.
@fragment
fn mean(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(source));
    // This texel's corner in the picture: 16 pixels a texel.
    let corner = floor(in.position.xy) * 16.0;
    var sum = 0.0;
    for (var y = 0; y < 8; y++) {
        for (var x = 0; x < 8; x++) {
            let p = corner + vec2<f32>(f32(x), f32(y)) * 2.0 + 1.0;
            sum += brightness(textureSampleLevel(source, linear_sampler, p * t, 0.0).rgb);
        }
    }
    return vec4<f32>(sum / 64.0, 0.0, 0.0, 1.0);
}

// The 13-tap down filter (Jimenez 2014): a box of 4 inner taps at half
// weight, four overlapping corner boxes at an eighth each.
fn down13(uv: vec2<f32>, first: bool) -> vec3<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(source));
    let a = tap(uv + t * vec2<f32>(-2.0, -2.0), first);
    let b = tap(uv + t * vec2<f32>(0.0, -2.0), first);
    let c = tap(uv + t * vec2<f32>(2.0, -2.0), first);
    let d = tap(uv + t * vec2<f32>(-1.0, -1.0), first);
    let e = tap(uv + t * vec2<f32>(1.0, -1.0), first);
    let f = tap(uv + t * vec2<f32>(-2.0, 0.0), first);
    let g = tap(uv, first);
    let h = tap(uv + t * vec2<f32>(2.0, 0.0), first);
    let i = tap(uv + t * vec2<f32>(-1.0, 1.0), first);
    let j = tap(uv + t * vec2<f32>(1.0, 1.0), first);
    let k = tap(uv + t * vec2<f32>(-2.0, 2.0), first);
    let l = tap(uv + t * vec2<f32>(0.0, 2.0), first);
    let m = tap(uv + t * vec2<f32>(2.0, 2.0), first);
    return (d + e + i + j) * 0.125 + (a + c + k + m) * 0.03125 + (b + f + h + l) * 0.0625 + g * 0.125;
}

@fragment
fn down_first(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(down13(in.uv, true), 1.0);
}

@fragment
fn down(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(down13(in.uv, false), 1.0);
}

// The 9-tap tent of the coarser level, one of its texels wide.
@fragment
fn up(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(source));
    let uv = in.uv;
    var s = tap(uv, false) * 4.0;
    s += (tap(uv + vec2<f32>(-t.x, 0.0), false) + tap(uv + vec2<f32>(t.x, 0.0), false) + tap(uv + vec2<f32>(0.0, -t.y), false) + tap(uv + vec2<f32>(0.0, t.y), false)) * 2.0;
    s += tap(uv - t, false) + tap(uv + t, false) + tap(uv + vec2<f32>(t.x, -t.y), false) + tap(uv + vec2<f32>(-t.x, t.y), false);
    return vec4<f32>(s / 16.0, 1.0);
}
#endif

#ifdef COMPOSITE
// The bloom over the picture, in linear light: screened (never past white,
// so a bright picture takes less) or added.
@fragment
fn composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let c = textureLoad(picture, vec2<i32>(in.position.xy), 0);
    if (outside_view(in.position.xy, post.rect)) {
        return c;
    }
    let b = textureSampleLevel(level0, linear_sampler, in.uv, 0.0).rgb * post.bloom.x;
    let p = to_linear(c.rgb);
    var o: vec3<f32>;
    if (post.bloom.z > 0.5) {
        o = p + b;
    } else {
        o = 1.0 - (1.0 - p) * (1.0 - min(b, vec3<f32>(1.0)));
    }
    return vec4<f32>(to_encoded(o), c.a);
}
#endif
