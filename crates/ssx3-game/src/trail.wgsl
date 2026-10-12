// The board trails (`trail.rs`; docs/code/effects.md, "The board's track"):
// the footprint marked in the frame's alpha, the depth reset where marked,
// then the faces, btrl MODULATEd by the vertex colour and blended, then the
// footprint where no face drew.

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
    // 1 at a vertex past the far plane, 0 before it: above 0 all over a
    // triangle with such a vertex (taken inside the pixel's coverage), which
    // the strips' routine (kind 3, pair 1857 into 599) doesn't draw in any
    // pass (docs/code/render.md, "The clip test").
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

// The footprint's alpha cleared (the vertex alpha, below 0x80).
@fragment
fn clear(in: Out) -> @location(0) vec4<f32> {
    if (in.past_far > 0.0) {
        discard;
    }
    return vec4<f32>(0.0);
}

// Set where the footprint lies in front (FBA).
@fragment
fn mark(in: Out) -> @location(0) vec4<f32> {
    if (in.past_far > 0.0) {
        discard;
    }
    return vec4<f32>(1.0);
}

#ifdef PUNCH
@group(1) @binding(0) var marks: texture_2d<f32>;

// The depth to the far plane where marked.
@fragment
fn punch(in: Out) -> @builtin(frag_depth) f32 {
    if (in.past_far > 0.0 || textureLoad(marks, vec2<i32>(in.position.xy), 0).r < 0.5) {
        discard;
    }
    return 0.0;
}
#endif

#ifdef FACE
@group(1) @binding(0) var trail_texture: texture_2d<f32>;
@group(1) @binding(1) var trail_sampler: sampler;

// MODULATE: (T * C) >> 7 per channel, at most 255; blended
// (Cs - Cd) * As + Cd with As read as 0x80 = 1.0.
fn modulate(in: Out) -> vec4<f32> {
    let t = round(textureSample(trail_texture, trail_sampler, in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.colour.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.colour.a / 128.0), 255.0);
    return vec4<f32>((rgb / 255.0), a / 128.0);
}

struct FaceOut {
    @location(0) colour: vec4<f32>,
    // FBA 1: the frame's alpha marked wherever a face draws.
    @location(1) drawn: vec4<f32>,
}

@fragment
fn face(in: Out) -> FaceOut {
    if (in.past_far > 0.0) {
        discard;
    }
    var out: FaceOut;
    out.colour = modulate(in);
    out.drawn = vec4<f32>(1.0);
    return out;
}

#ifdef FIXUP
@group(2) @binding(0) var drawn: texture_2d<f32>;

// The footprint where no face drew (DATE, DATM 0).
@fragment
fn fixup(in: Out) -> @location(0) vec4<f32> {
    if (in.past_far > 0.0 || textureLoad(drawn, vec2<i32>(in.position.xy), 0).r > 0.5) {
        discard;
    }
    return modulate(in);
}
#endif
#endif
