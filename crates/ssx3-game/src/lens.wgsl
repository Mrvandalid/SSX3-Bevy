// The sun, its lens flares and the light glows (`lens.rs`;
// docs/code/effects.md, "The sun, glows and lens flares"): sprites laid out
// on the CPU in the game's 512 x 512 frame. A sprite read back takes its
// alpha x its visibility as the last frame's read left it (`read_back`, after the
// frame: `lensfx_after_frame` with `lensfx_visibility`); one not read back
// (a far glow) is drawn where it is no farther than the scene (ZTST
// GEQUAL). The texture MODULATEd by the vertex colour (texel * colour >> 7),
// added Cs * As >> 7 + Cd (ALPHA_1 mode 7).

struct View {
    clip_from_world: mat4x4<f32>,
    // The view's viewport on the 512 x 512 frame (x, y, w, h).
    frame_view: vec4<f32>,
    // That viewport's texels in the depth texture (x, y, w, h); w 0: all.
    texels: vec4<f32>,
}

#ifdef MULTISAMPLED
alias Depth = texture_depth_multisampled_2d;
#else
alias Depth = texture_depth_2d;
#endif

// A read-back: the test and read rectangles in frame pixels (a test 0 wide
// writes 0: the sun off the screen), the point (Bevy metres) and the slot.
struct Read {
    test: vec4<f32>,
    rect: vec4<f32>,
    point: vec3<f32>,
    slot: f32,
}

@group(0) @binding(0) var<uniform> view: View;

#ifdef READ
// The read-back's stage.
@group(0) @binding(1) var read_depth: Depth;
@group(0) @binding(2) var<storage, read> reads: array<Read>;
@group(0) @binding(3) var<storage, read_write> visibility: array<f32>;
#else
// The vertex and fragment stages: the visibilities, the art and the depth.
@group(0) @binding(1) var<storage, read> seen: array<f32>;
@group(1) @binding(0) var lens_texture: texture_2d<f32>;
@group(1) @binding(1) var sun1_texture: texture_2d<f32>;
@group(1) @binding(2) var sun2_texture: texture_2d<f32>;
@group(1) @binding(3) var shal_texture: texture_2d<f32>;
@group(1) @binding(4) var mhal_texture: texture_2d<f32>;
@group(1) @binding(5) var art_sampler: sampler;
@group(1) @binding(6) var depth_texture: Depth;
#endif

struct Vertex {
    @location(0) ndc: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) rgb: vec3<f32>,
    // The alpha's two factors, around the visibility.
    @location(3) alpha: vec2<f32>,
    @location(4) texture: f32,
    // The visibility's slot; below 0, depth-tested at its point.
    @location(5) slot: f32,
    @location(6) point: vec3<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) rgb: vec3<f32>,
    @location(2) alpha: f32,
    @location(3) texture: f32,
    // The point's depth for the GEQUAL test; below 0 none.
    @location(4) depth: f32,
}

#ifdef READ
// The scene's depth under a frame pixel: the port's texel at its centre.
fn scene_depth(x: i32, y: i32) -> f32 {
    var origin = vec2<f32>(0.0);
    var size = vec2<f32>(textureDimensions(read_depth));
    if view.texels.z > 0.0 {
        origin = view.texels.xy;
        size = view.texels.zw;
    }
    let at = (vec2<f32>(f32(x), f32(y)) + 0.5 - view.frame_view.xy) / view.frame_view.zw;
    let texel = vec2<i32>(origin + at * size);
    return textureLoad(read_depth, texel, 0);
}

// `lensfx_visibility`: the read rectangle's pixels inside the test one are
// counted, those where the scene is no nearer than the point seen; all of
// the test rectangle on the screen gives seen / total, else what lies beyond
// half its area, held at 0.
fn measure(test: vec4<f32>, rect: vec4<f32>, depth: f32) -> f32 {
    let t = vec4<i32>(test);
    let r = vec4<i32>(rect);
    var total = 0.0;
    var seen = 0.0;
    for (var y = r.y; y < r.y + r.w; y++) {
        for (var x = r.x; x < r.x + r.z; x++) {
            if (x >= t.x && x < t.x + t.z && y >= t.y && y < t.y + t.w) {
                total += 1.0;
                if (scene_depth(x, y) <= depth) {
                    seen += 1.0;
                }
            }
        }
    }
    let area = test.z * test.w;
    if (total == area) {
        return seen / total;
    }
    let half = area * 0.5;
    return max((seen - half) / half, 0.0);
}

// `lensfx_after_frame`: each read into its slot, for the next frame.
@compute @workgroup_size(64)
fn read_back(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= arrayLength(&reads)) {
        return;
    }
    let r = reads[id.x];
    var v = 0.0;
    if (r.test.z > 0.0) {
        let clip = view.clip_from_world * vec4<f32>(r.point, 1.0);
        v = measure(r.test, r.rect, clip.z / clip.w);
    }
    visibility[u32(r.slot)] = v;
}
#else

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    out.position = vec4<f32>(v.ndc, 0.0, 1.0);
    out.uv = v.uv;
    out.rgb = v.rgb;
    out.texture = v.texture;
    let clip = view.clip_from_world * vec4<f32>(v.point, 1.0);
    var a = v.alpha.x * v.alpha.y;
    out.depth = clip.z / clip.w;
    if (v.slot >= 0.0) {
        a = v.alpha.x * seen[u32(v.slot)] * v.alpha.y;
        out.depth = -1.0;
    }
    // The renderer's byte: x 128 truncated, the low byte kept.
    out.alpha = f32(u32(max(a * 128.0, 0.0)) & 255u);
    return out;
}

fn texel(index: u32, uv: vec2<f32>) -> vec4<f32> {
    var t: vec4<f32>;
    switch index {
        case 0u: { t = textureSampleLevel(lens_texture, art_sampler, uv, 0.0); }
        case 1u: { t = textureSampleLevel(sun1_texture, art_sampler, uv, 0.0); }
        case 2u: { t = textureSampleLevel(sun2_texture, art_sampler, uv, 0.0); }
        case 3u: { t = textureSampleLevel(shal_texture, art_sampler, uv, 0.0); }
        default: { t = textureSampleLevel(mhal_texture, art_sampler, uv, 0.0); }
    }
    return t;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    if (in.depth >= 0.0) {
        let scene = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);
        if (in.depth < scene) {
            discard;
        }
    }
    let t = round(texel(u32(in.texture), in.uv) * 255.0);
    let rgb = min(floor(t.rgb * in.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * in.alpha / 128.0), 255.0);
    let add = min(floor(rgb * a / 128.0), vec3<f32>(255.0));
    return vec4<f32>((add / 255.0), 0.0);
}
#endif
