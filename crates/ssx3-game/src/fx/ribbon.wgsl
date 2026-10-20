// The riders' ribbons (`ribbon.rs`; docs/code/effects.md): the strip
// routines' triangles, the texture MODULATEd by the vertex colour (texel *
// colour >> 7), drawn where nearer than the scene (ZTST GREATER, no Z
// write; with GEQUAL, the default state's ZTST GEQUAL and ATST GREATER with
// AREF 0, as the anger mark draws) and blended by the record's ALPHA_1 mode: (Cs - Cd) * As + Cd, or
// with ADD, Cs * As + Cd.

@group(0) @binding(0) var<uniform> clip_from_world: mat4x4<f32>;
@group(1) @binding(0) var ribbon_texture: texture_2d<f32>;
@group(1) @binding(1) var ribbon_sampler: sampler;
#ifdef MULTISAMPLED
@group(1) @binding(2) var depth_texture: texture_depth_multisampled_2d;
#else
@group(1) @binding(2) var depth_texture: texture_depth_2d;
#endif

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    // The GS's vertex colour, 0-255 a channel, 128 as 1.0.
    @location(2) colour: vec4<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    // S and T over Q, divided by w: with perspective.
    @location(0) uv: vec2<f32>,
    // Gouraud, linear on the screen as the GS's.
    @location(1) @interpolate(linear) colour: vec4<f32>,
    // 1 at a vertex past the far plane, 0 before it: above 0 all over a
    // triangle with such a vertex (taken inside the pixel's coverage), which
    // the strips' routine (kind 3, pair 599) doesn't draw
    // (docs/code/render.md, "The clip test").
    @location(2) @interpolate(perspective, centroid) past_far: f32,
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    out.position = clip_from_world * vec4<f32>(v.position, 1.0);
    out.uv = v.uv;
    out.colour = v.colour;
    // Bevy's depth is reversed, 0 at the far plane.
    out.past_far = select(0.0, 1.0, out.position.z < 0.0);
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    if (in.past_far > 0.0) {
        discard;
    }
    let scene = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);
#ifdef GEQUAL
    if (in.position.z < scene) {
        discard;
    }
#else
    if (in.position.z <= scene) {
        discard;
    }
#endif
    let t = round(textureSample(ribbon_texture, ribbon_sampler, in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.colour.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.colour.a / 128.0), 255.0);
#ifdef GEQUAL
    if (a <= 0.0) {
        discard;
    }
#endif
#ifdef ADD
    // Cs * As >> 7, the sum held to 255 as the GS's COLCLAMP.
    let lit = min(floor(rgb * a / 128.0), vec3<f32>(255.0));
    return vec4<f32>((lit / 255.0), 0.0);
#else
    return vec4<f32>((rgb / 255.0), a / 128.0);
#endif
}
