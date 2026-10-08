// The light glow (`glow.rs`; docs/code/render.md, "Full-screen passes"),
// in the GS's 8-bit values: the shrink with its threshold, the halvings
// and the add-backs over the frame. The buffers hold bytes / 255.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Glow {
    // shrink, threshold, threshold FIX, tap
    a: vec4<f32>,
    // frame FIX, enabled
    b: vec4<f32>,
    strengths: vec4<f32>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> glow: Glow;
#ifdef COMPOSITE
@group(0) @binding(2) var level0: texture_2d<f32>;
@group(0) @binding(3) var level1: texture_2d<f32>;
@group(0) @binding(4) var level2: texture_2d<f32>;
@group(0) @binding(5) var level3: texture_2d<f32>;
#endif

// The halvings' second tap, four texels from the first (`[gp+0x1320]`).
const TAP_SPREAD: f32 = 4.0;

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

fn screen_bytes(p: vec2<i32>) -> vec3<f32> {
    return round(clamp(to_gs(textureLoad(source, p, 0).rgb), vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0);
}

fn level_bytes(t: texture_2d<f32>, p: vec2<i32>) -> vec3<f32> {
    return round(textureLoad(t, p, 0).rgb * 255.0);
}

// The GS's bilinear filter at (u, v) in texels: texel centres at + 0.5,
// the fraction in sixteenths, the corners held to the texture (the
// draws' region clamp).
struct Corners {
    p00: vec2<i32>,
    p10: vec2<i32>,
    p01: vec2<i32>,
    p11: vec2<i32>,
    f: vec2<f32>,
}

fn corners(uv: vec2<f32>, size: vec2<i32>) -> Corners {
    let t = uv - vec2<f32>(0.5);
    let i = floor(t);
    let f = floor((t - i) * 16.0) / 16.0;
    let lo = clamp(vec2<i32>(i), vec2<i32>(0), size - 1);
    let hi = clamp(vec2<i32>(i) + 1, vec2<i32>(0), size - 1);
    return Corners(lo, vec2<i32>(hi.x, lo.y), vec2<i32>(lo.x, hi.y), hi, f);
}

fn blend(c: Corners, t00: vec3<f32>, t10: vec3<f32>, t01: vec3<f32>, t11: vec3<f32>) -> vec3<f32> {
    return floor(mix(mix(t00, t10, c.f.x), mix(t01, t11, c.f.x), c.f.y));
}

fn bilinear_level(t: texture_2d<f32>, uv: vec2<f32>) -> vec3<f32> {
    let c = corners(uv, vec2<i32>(textureDimensions(t)));
    return blend(c, level_bytes(t, c.p00), level_bytes(t, c.p10), level_bytes(t, c.p01), level_bytes(t, c.p11));
}

// The shrink (`0x36B518`, one tap) of the frame into the 256 × 256 buffer,
// × s3 >> 7, then the threshold (`glow_threshold`): (buffer − s0) × s1 >> 7,
// held to 0–255.
@fragment
fn shrink(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let p = floor(in.position.xy);
    let size = vec2<f32>(textureDimensions(source));
    let uv = vec2<f32>(0.5) + p * size / 256.0;
    let c = corners(uv, vec2<i32>(size));
    let t = blend(c, screen_bytes(c.p00), screen_bytes(c.p10), screen_bytes(c.p01), screen_bytes(c.p11));
    let shrunk = min(floor(t * glow.a.x / 128.0), vec3<f32>(255.0));
    let out = clamp(floor((shrunk - glow.a.y) * glow.a.z / 128.0), vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>(out / 255.0, 1.0);
}

// A halving (`0x36B518`, four taps): each tap × s2 / 4 >> 7, added and held
// to 255, the second four texels on in both, the third in u, the fourth in
// v, across the source less those four.
@fragment
fn halve(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let p = floor(in.position.xy);
    let src = vec2<f32>(textureDimensions(source));
    let base = vec2<f32>(0.5) + p * (src - vec2<f32>(TAP_SPREAD)) / (src * 0.5);
    var sum = vec3<f32>(0.0);
    let offsets = array<vec2<f32>, 4>(vec2<f32>(0.0, 0.0), vec2<f32>(TAP_SPREAD, TAP_SPREAD), vec2<f32>(TAP_SPREAD, 0.0), vec2<f32>(0.0, TAP_SPREAD));
    for (var k = 0; k < 4; k++) {
        let tap = min(floor(bilinear_level(source, base + offsets[k]) * glow.a.w / 128.0), vec3<f32>(255.0));
        sum = min(sum + tap, vec3<f32>(255.0));
    }
    return vec4<f32>(sum / 255.0, 1.0);
}

#ifdef COMPOSITE
// One add-back (`0x36BED8`): the buffer stretched over the frame (u from
// half a texel, v from 0), × the strength >> 7; the frame × s4 >> 7 + it.
fn add_back(frame: vec3<f32>, t: texture_2d<f32>, strength: f32, p: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    if (strength <= 0.0) {
        return frame;
    }
    let n = vec2<f32>(textureDimensions(t));
    let uv = vec2<f32>(0.5 + p.x * n.x / size.x, p.y * n.y / size.y);
    let g = min(floor(bilinear_level(t, uv) * strength / 128.0), vec3<f32>(255.0));
    return min(floor(frame * glow.b.x / 128.0) + g, vec3<f32>(255.0));
}

@fragment
fn composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let p = floor(in.position.xy);
    let c = textureLoad(source, vec2<i32>(p), 0);
    let size = vec2<f32>(textureDimensions(source));
    var frame = round(clamp(to_gs(c.rgb), vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0);
    frame = add_back(frame, level0, glow.strengths.x, p, size);
    frame = add_back(frame, level1, glow.strengths.y, p, size);
    frame = add_back(frame, level2, glow.strengths.z, p, size);
    frame = add_back(frame, level3, glow.strengths.w, p, size);
    return vec4<f32>(to_linear(frame / 255.0), c.a);
}
#endif
