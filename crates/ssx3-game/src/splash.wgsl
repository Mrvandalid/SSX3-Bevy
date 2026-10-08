// Snow on the lens (`splash.rs`; docs/code/effects.md, *Screen
// splashes*): the billboards' quads on the 640 x 480 screen, flat
// coloured, the texture MODULATEd by the colour (texel * colour >> 7), no
// depth test, blended by ALPHA_1 mode 5: (Cs - Cd) * As + Cd.

@group(0) @binding(0) var splash_texture: texture_2d<f32>;
@group(0) @binding(1) var splash_sampler: sampler;

struct Vertex {
    // The screen place as normalised device coordinates.
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // The GS's vertex colour, 0-255 a channel, 128 as 1.0.
    @location(2) colour: vec4<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // PRIM 0x54: flat shaded.
    @location(1) @interpolate(flat) colour: vec4<f32>,
}

// The 8-bit value the frame buffer would hold, as linear light for Bevy's
// target (`gs.rs`).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    out.position = vec4<f32>(v.position, 0.0, 1.0);
    out.uv = v.uv;
    out.colour = v.colour;
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let t = round(textureSample(splash_texture, splash_sampler, in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.colour.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.colour.a / 128.0), 255.0);
    return vec4<f32>(to_linear(rgb / 255.0), a / 128.0);
}
