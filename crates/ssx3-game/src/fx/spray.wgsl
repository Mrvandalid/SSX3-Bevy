// The game's layer-7 sprites (`spray.rs`; docs/code/effects.md, "Snow
// spray", "Sparks, grind flashes and board dust"): half a side the
// particle's size at its depth through the projection's x and y scales, at
// most its routine's bound (routine 320: 128 of the 512-pixel frame's
// pixels, routine 0: 64, `renderer_sprite`: none); the texture MODULATEd by
// the particle's colour (texel * colour >> 7), drawn where the sprite is
// nearer than the scene (ZTST GREATER, or with GEQUAL no farther; no Z
// write) and blended (Cs - Cd) * As + Cd up to As 1, its
// pixels past that left as they are for the carry's draw (CARRY: the GS's
// integers from a copy of the frame as the run left it, `spray.rs`), or
// with ADDITIVE Cs * As, which the pipeline adds to the frame or takes off
// it (ALPHA modes 7 and 9).

struct View {
    clip_from_world: mat4x4<f32>,
    // The projection's x and y scales.
    scale: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var spray_texture: texture_2d<f32>;
@group(1) @binding(1) var spray_sampler: sampler;
#ifdef MULTISAMPLED
@group(1) @binding(2) var depth_texture: texture_depth_multisampled_2d;
#else
@group(1) @binding(2) var depth_texture: texture_depth_2d;
#endif
#ifdef CARRY
@group(1) @binding(3) var frame_copy: texture_2d<f32>;
#endif

struct Vertex {
    @location(0) centre: vec3<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) rgba: vec4<f32>,
    @location(4) half: f32,
    // The bound on half the side (NDC).
    @location(5) cap: f32,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) rgba: vec4<f32>,
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    var clip = view.clip_from_world * vec4<f32>(v.centre, 1.0);
    // The routine's |scale x size / w| on the screen, held to the bound.
    let half = min(abs(view.scale.xy * v.half / clip.w), vec2<f32>(v.cap));
    clip = vec4<f32>(clip.xy + v.corner * half * clip.w, clip.zw);
    out.position = clip;
    out.uv = v.uv;
    out.rgba = v.rgba;
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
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
    let t = round(textureSample(spray_texture, spray_sampler, in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.rgba.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.rgba.a / 128.0), 255.0);
#ifdef ADDITIVE
    // Cs * As (As 128 for 1.0, up to 255), added to the frame.
    return vec4<f32>((min(floor(rgb * a / 128.0), vec3<f32>(255.0)) / 255.0), 0.0);
#else
    let f = a / 128.0;
#ifdef CARRY
    if (f <= 1.0) {
        discard;
    }
    // The GS's blend on the frame's integers: (Cs - Cd) x As >> 7 + Cd,
    // floored, held to 0-255.
    let cd = round(textureLoad(frame_copy, vec2<i32>(floor(in.position.xy)), 0).rgb * 255.0);
    return vec4<f32>(clamp(cd + floor((rgb - cd) * a / 128.0), vec3<f32>(0.0), vec3<f32>(255.0)) / 255.0, 1.0);
#else
    // Past 1, alpha 0: the frame as it was.
    return vec4<f32>(rgb / 255.0, select(f, 0.0, f > 1.0));
#endif
#endif
}
