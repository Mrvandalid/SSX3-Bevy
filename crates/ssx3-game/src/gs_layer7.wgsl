// The world's flag-8 models on layer 7 (`gs_layer7.rs`; docs/code/render.md,
// "Models"): the texture MODULATEd by the vertex colour ((T * C) >> 7, at
// most 255), at the GS's mipmap level for the depth, drawn where the mesh
// is at least as near as the scene (ZTST GEQUAL) without writing the depth,
// and added: Cs * As + Cd (ALPHA_1 mode 7). A triangle with a vertex past
// the far plane isn't drawn (the kind-3 program's clip test).

struct View {
    clip_from_world: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var base_texture: texture_2d<f32>;
@group(1) @binding(1) var base_sampler: sampler;
#ifdef MULTISAMPLED
@group(1) @binding(2) var depth_texture: texture_depth_multisampled_2d;
#else
@group(1) @binding(2) var depth_texture: texture_depth_2d;
#endif

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) rgba: vec4<f32>,
    @location(3) clamp: vec2<f32>,
    // The texture's mipmap K / 16.
    @location(4) k: f32,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // The GS's vertex colour: Gouraud, linear on the screen.
    @location(1) @interpolate(linear) rgba: vec4<f32>,
    // The depth (cm), for the mipmap level.
    @location(2) depth: f32,
    @location(3) @interpolate(flat) clamp: vec2<f32>,
    @location(4) @interpolate(perspective, centroid) past_far: f32,
    @location(5) @interpolate(flat) k: f32,
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    out.position = view.clip_from_world * vec4<f32>(v.position, 1.0);
    out.depth = out.position.w * 100.0;
    // Bevy's depth is reversed: below 0 past the far plane.
    out.past_far = select(0.0, 1.0, out.position.z < 0.0);
    out.uv = v.uv;
    out.rgba = v.rgba;
    out.clamp = v.clamp;
    out.k = v.k;
    return out;
}

// As `gs_model.wgsl`'s: log2(1/Q) + K, held to the texture's levels.
fn gs_lod(depth: f32, levels: u32, k: f32) -> f32 {
    return clamp(log2(max(depth, 1.0)) + k, 0.0, f32(levels - 1u));
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let scene = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);
    // GEQUAL in the GS's Z (larger nearer), as Bevy's reversed depth.
    if (in.position.z < scene || in.past_far > 0.0) {
        discard;
    }
    let lod = gs_lod(in.depth, textureNumLevels(base_texture), in.k);
    let half = 0.5 / vec2<f32>(textureDimensions(base_texture, u32(ceil(lod))));
    let uv = select(in.uv, clamp(in.uv, half, 1.0 - half), in.clamp != vec2<f32>(0.0));
    let t = round(textureSampleLevel(base_texture, base_sampler, uv, lod) * 255.0);
    let rgb = min(floor(t.rgb * in.rgba.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.rgba.a / 128.0), 255.0);
    // Cs * As (As 128 for 1.0, up to 255), added to the frame.
    return vec4<f32>(min(floor(rgb * a / 128.0), vec3<f32>(255.0)) / 255.0, 0.0);
}
