// The `ambient-occlusion` mod (`mods/post.rs`, docs/mods.md): occlusion
// from the depth alone (the GS's materials write no normals). Each pixel's
// place and normal are rebuilt from the depth; a spiral of samples within
// the radius counts how far each rises above the surface's plane, fading
// with its distance. The composite blurs it over 5 × 5 pixels of like depth
// and multiplies it into the picture (in linear light). No depth (the sky):
// no occlusion.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Post {
    bloom: vec4<f32>,
    // strength, radius (m), samples, the projection's y scale
    ao: vec4<f32>,
    bloom_scale: vec4<f32>,
    rect: vec4<f32>,
    view_from_clip: mat4x4<f32>,
}

#ifdef COMPOSITE
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var occlusion_texture: texture_2d<f32>;
#ifdef MULTISAMPLED
@group(0) @binding(2) var depth_texture: texture_depth_multisampled_2d;
#else
@group(0) @binding(2) var depth_texture: texture_depth_2d;
#endif
@group(0) @binding(3) var<uniform> post: Post;
#else
#ifdef MULTISAMPLED
@group(0) @binding(0) var depth_texture: texture_depth_multisampled_2d;
#else
@group(0) @binding(0) var depth_texture: texture_depth_2d;
#endif
@group(0) @binding(1) var<uniform> post: Post;
#endif

fn outside_view(p: vec2<f32>, r: vec4<f32>) -> bool {
    return p.x < r.x || p.y < r.y || p.x >= r.z || p.y >= r.w;
}

// The view's rectangle, held to the target (one view: the whole target).
fn view_rect() -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(depth_texture));
    return vec4<f32>(max(post.rect.xy, vec2<f32>(0.0)), min(post.rect.zw, size));
}

// A pixel's depth (sample 0; reversed: 0 where nothing was drawn).
fn depth_at(p: vec2<i32>) -> f32 {
    return textureLoad(depth_texture, p, 0);
}

// The view-space place of a pixel centre at a depth.
fn view_place(p: vec2<f32>, depth: f32, r: vec4<f32>) -> vec3<f32> {
    let uv = (p - r.xy) / (r.zw - r.xy);
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let v = post.view_from_clip * ndc;
    return v.xyz / v.w;
}

// The view-space distance along the view at a depth.
fn view_z(depth: f32) -> f32 {
    let v = post.view_from_clip * vec4<f32>(0.0, 0.0, depth, 1.0);
    return -v.z / v.w;
}

#ifndef COMPOSITE
// A neighbour's place, and its step from the pixel's: none (far) where
// nothing was drawn, so the other side is taken.
fn step_to(q: vec2<i32>, p: vec3<f32>, r: vec4<f32>) -> vec4<f32> {
    let d = depth_at(q);
    if (d <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1e30);
    }
    let v = view_place(vec2<f32>(q) + 0.5, d, r) - p;
    return vec4<f32>(v, abs(v.z));
}

// The step along an axis: toward the neighbour of the nearer depth (so an
// edge takes the surface the pixel is on); none if neither was drawn.
fn axis_step(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    if (b.w < a.w) {
        return vec4<f32>(b.xyz, b.w);
    }
    return vec4<f32>(-a.xyz, a.w);
}

@fragment
fn occlusion(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let r = view_rect();
    if (outside_view(in.position.xy, r)) {
        return vec4<f32>(1.0);
    }
    let xy = vec2<i32>(in.position.xy);
    let d = depth_at(xy);
    if (d <= 0.0) {
        return vec4<f32>(1.0);
    }
    let lo = vec2<i32>(r.xy);
    let hi = vec2<i32>(r.zw) - 1;
    let p = view_place(in.position.xy, d, r);
    // The normal from the nearer of the neighbours each way; facing the
    // eye where a pixel has no drawn neighbour on an axis (a thin cable).
    let dx = axis_step(step_to(clamp(xy - vec2<i32>(1, 0), lo, hi), p, r), step_to(clamp(xy + vec2<i32>(1, 0), lo, hi), p, r));
    let dy = axis_step(step_to(clamp(xy - vec2<i32>(0, 1), lo, hi), p, r), step_to(clamp(xy + vec2<i32>(0, 1), lo, hi), p, r));
    var n = -normalize(p);
    let c = cross(dx.xyz, dy.xyz);
    if (dx.w < 1e29 && dy.w < 1e29 && dot(c, c) > 0.0) {
        n = normalize(c);
        if (dot(n, p) > 0.0) {
            n = -n;
        }
    }
    let radius = post.ao.y;
    // The radius on the screen, in pixels.
    let height = r.w - r.y;
    let pixels = min(radius * post.ao.w * 0.5 * height / max(-p.z, 1e-3), 0.25 * height);
    if (pixels < 1.0) {
        return vec4<f32>(1.0);
    }
    let count = u32(post.ao.z);
    // A turn of the spiral per pixel (interleaved gradient noise).
    let noise = fract(52.982919 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715))));
    var occluded = 0.0;
    for (var i = 0u; i < count; i++) {
        let t = (f32(i) + 0.5 + 0.5 * noise) / f32(count);
        let a = f32(i) * 2.3999632 + noise * 6.2831853;
        let s = in.position.xy + vec2<f32>(cos(a), sin(a)) * t * pixels;
        if (outside_view(s, r)) {
            continue;
        }
        let sd = depth_at(vec2<i32>(s));
        if (sd <= 0.0) {
            continue;
        }
        let q = view_place(floor(s) + 0.5, sd, r);
        let v = q - p;
        let dist2 = dot(v, v);
        let rise = dot(n, v) * inverseSqrt(max(dist2, 1e-6));
        occluded += max(rise - 0.1, 0.0) * max(1.0 - dist2 / (radius * radius), 0.0);
    }
    let ao = clamp(1.0 - post.ao.x * 2.0 * occluded / f32(count), 0.0, 1.0);
    return vec4<f32>(ao, 0.0, 0.0, 1.0);
}
#endif

#ifdef COMPOSITE
@fragment
fn composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let xy = vec2<i32>(in.position.xy);
    let c = textureLoad(picture, xy, 0);
    let r = view_rect();
    if (outside_view(in.position.xy, r)) {
        return c;
    }
    let d = depth_at(xy);
    if (d <= 0.0) {
        return c;
    }
    let z = view_z(d);
    let lo = vec2<i32>(r.xy);
    let hi = vec2<i32>(r.zw) - 1;
    var sum = 0.0;
    var weight = 0.0;
    for (var y = -2; y <= 2; y++) {
        for (var x = -2; x <= 2; x++) {
            let s = clamp(xy + vec2<i32>(x, y), lo, hi);
            let sd = depth_at(s);
            // Only pixels of about the same depth: the blur stops at edges.
            let w = select(0.0, max(1.0 - abs(view_z(sd) - z) / (0.05 * z), 0.0), sd > 0.0);
            sum += textureLoad(occlusion_texture, s, 0).r * w;
            weight += w;
        }
    }
    let ao = select(1.0, sum / weight, weight > 0.0);
    // × ao in linear light: the encoded bytes × ao^(1/2.2).
    return vec4<f32>(c.rgb * pow(ao, 1.0 / 2.2), c.a);
}
#endif
