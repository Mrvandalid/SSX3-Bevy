// The board trails (`trail.rs`; docs/code/effects.md, "The board's track"):
// the footprint marked in the frame's alpha, the depth reset where marked,
// then the faces, btrl MODULATEd by the vertex colour and blended.

@group(0) @binding(0) var<uniform> clip_from_world: mat4x4<f32>;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    // The GS's vertex colour, 0-255 a channel, 128 as 1.0.
    @location(2) colour: vec4<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Gouraud, linear on the screen as the GS's.
    @location(1) @interpolate(linear) colour: vec4<f32>,
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    out.position = clip_from_world * vec4<f32>(v.position, 1.0);
    out.uv = v.uv;
    out.colour = v.colour;
    return out;
}

// The footprint's alpha cleared (the vertex alpha, below 0x80).
@fragment
fn clear(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

// Set where the footprint lies in front (FBA).
@fragment
fn mark(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}

#ifdef PUNCH
@group(1) @binding(0) var marks: texture_2d<f32>;

// The depth to the far plane where marked.
@fragment
fn punch(in: Out) -> @builtin(frag_depth) f32 {
    if (textureLoad(marks, vec2<i32>(in.position.xy), 0).a < 0.5) {
        discard;
    }
    return 0.0;
}
#endif

#ifdef FACE
@group(1) @binding(0) var trail_texture: texture_2d<f32>;
@group(1) @binding(1) var trail_sampler: sampler;

// The 8-bit value the frame buffer would hold, as linear light for Bevy's
// sRGB target (`gs.rs`).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// MODULATE: (T * C) >> 7 per channel, at most 255; blended
// (Cs - Cd) * As + Cd with As read as 0x80 = 1.0.
@fragment
fn face(in: Out) -> @location(0) vec4<f32> {
    let t = round(textureSample(trail_texture, trail_sampler, in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.colour.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.colour.a / 128.0), 255.0);
    return vec4<f32>(to_linear(rgb / 255.0), a / 128.0);
}
#endif
