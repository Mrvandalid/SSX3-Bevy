// The snow's sparkles (`sparkle.rs`; docs/code/render.md, "Sparkles"): the
// kind-4 routine's sprites, half a sparkle 10 cm at its depth and at most
// 3 pixels, gltr MODULATEd by the vertex alpha, brightening the frame by As
// (ALPHA_1 mode 21, Cd * As + Cd). Their test, GREATER 92, changes nothing:
// a failing pixel is blended all the same (AFAIL FB_ONLY) and only its depth
// write dropped, which Z writes off has none of.

struct View {
    clip_from_world: mat4x4<f32>,
    // The projection's x and y scales, the half-size's bound (NDC) and
    // half a sparkle (metres).
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var sparkle_texture: texture_2d<f32>;
@group(1) @binding(1) var sparkle_sampler: sampler;

struct Vertex {
    @location(0) centre: vec3<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) alpha: f32,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    var clip = view.clip_from_world * vec4<f32>(v.centre, 1.0);
    // The routine's |size x scale / w|, held to [0, 3] pixels.
    let half = min(abs(view.params.xy * view.params.w / clip.w), vec2<f32>(view.params.z));
    clip = vec4<f32>(clip.xy + v.corner * half * clip.w, clip.zw);
    out.position = clip;
    out.uv = v.uv;
    out.alpha = v.alpha;
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let t = round(textureSample(sparkle_texture, sparkle_sampler, in.uv) * 255.0);
    let a = min(floor(t.a * in.alpha / 128.0), 255.0);
    return vec4<f32>(vec3<f32>(a / 128.0), 0.0);
}
