// A rider's part as the kind-6 VU1 program draws it (`gs.rs`, `RiderMaterial`;
// docs/code/render.md, "Characters" and "Light sets"): the vertex colour is the
// rider's light set evaluated at the normal turned into world axes by its
// bone, each channel x 255 (pair 554) clamped and truncated, alpha included;
// the texture under HIGHLIGHT2 (TFX 3, which `gfx_draw_character` sets on
// every part's texture through `0x37C708`): the colour T x C >> 7 plus the
// vertex alpha (the rim lobe: a rim light), the alpha the texture's own.

#import bevy_pbr::{mesh_functions, view_transformations::position_world_to_clip}
#import bevy_pbr::mesh_view_bindings::view
#import ssx3::looks_bindings::{sharp_on, sharp, sharp_sampler, edges_on}
#import ssx3::looks::edge_cover
#ifdef SKINNED
#import bevy_pbr::skinning
#endif

struct RiderParams {
    // ATST GREATER this when blended; negative for no test.
    aref: f32,
    blend: u32,
    // The material's slot (`dynamic.rs`), holding its light set in place of
    // `light`; 0 for none.
    slot: u32,
    light: array<vec4<f32>, 10>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: RiderParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
struct RiderSlot {
    light: array<vec4<f32>, 10>,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var<storage, read> slots: array<RiderSlot>;

// The light set's coefficients: the material's slot's, if it has one, else
// its own.
fn light_coefficient(k: u32) -> vec4<f32> {
    if params.slot != 0u {
        return slots[params.slot].light[k];
    }
    return params.light[k];
}

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
#ifdef VERTEX_NORMALS
    @location(1) normal: vec3<f32>,
#endif
#ifdef VERTEX_UVS_A
    @location(2) uv: vec2<f32>,
#endif
#ifdef SKINNED
    @location(6) joint_indices: vec4<u32>,
    @location(7) joint_weights: vec4<f32>,
#endif
}

struct RiderVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // The GS's vertex colour, 0-255 a channel: Gouraud, linear on the screen.
    @location(1) @interpolate(linear) color: vec4<f32>,
    // 1 at a vertex outside the volume the kind-6 program's clip test
    // keeps, 0 inside: above 0 all over a triangle with such a vertex (taken
    // inside the pixel's coverage), which isn't drawn (docs/code/render.md,
    // "The clip test").
    @location(2) @interpolate(perspective, centroid) outside: f32,
}

// Pair 115's lighting: c0 + c1 x^2 + c2 y^2 + c3 z^2 + c4 xy + c5 zx + c6 yz +
// c7 x + c8 y + c9 z with the coefficients x 255, every channel, held to
// 0-255 and truncated (FTOI0).
fn light(n: vec3<f32>) -> vec4<f32> {
    let t = array<f32, 10>(1.0, n.x * n.x, n.y * n.y, n.z * n.z, n.x * n.y, n.z * n.x, n.y * n.z, n.x, n.y, n.z);
    var sum = vec4<f32>(0.0);
    for (var k = 0u; k < 10u; k++) {
        sum = sum + light_coefficient(k) * 255.0 * t[k];
    }
    return trunc(clamp(sum, vec4<f32>(0.0), vec4<f32>(255.0)));
}

@vertex
fn vertex(vertex: Vertex) -> RiderVertexOutput {
    var out: RiderVertexOutput;
    let mesh_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
#ifdef SKINNED
    let world_from_local = skinning::skin_model(vertex.joint_indices, vertex.joint_weights, vertex.instance_index);
#else
    let world_from_local = mesh_from_local;
#endif
    let world = world_from_local * vec4<f32>(vertex.position, 1.0);
    out.position = position_world_to_clip(world.xyz);
    // Pair 115's `clipw` on the vertex through the guard band's clip matrix
    // (VU 0-3): outside when nearer than the near plane or past the far one
    // (Bevy's reversed depth: above w, below 0), or beyond the guard band,
    // 2048 / 512 = 4 half-widths and half-heights of the 512 x 512 viewport
    // off its centre (`render_set_projection`), the game's 4:3 picture
    // across: here x by the window's own aspect, the height as the game's.
    let c = out.position;
    let guard_x = 16.0 / 3.0 * view.clip_from_view[0][0] / view.clip_from_view[1][1];
    let outside = c.z < 0.0 || c.z > c.w || abs(c.x) > guard_x * c.w || abs(c.y) > 4.0 * c.w;
    out.outside = select(0.0, 1.0, outside);
#ifdef VERTEX_UVS_A
    out.uv = vertex.uv;
#endif
    out.color = vec4<f32>(128.0);
#ifdef VERTEX_NORMALS
    // The normal by the bone's rows as they stand (blended, not
    // renormalised: pair 115 reads the rows routine 16 keeps at VU 117 on),
    // without the model's placing scale, in game axes: Bevy's (x, y, z) is
    // the game's (x, z, -y).
    let m = mat3x3<f32>(world_from_local[0].xyz, world_from_local[1].xyz, world_from_local[2].xyz);
    let n = m * vertex.normal / length(mesh_from_local[0].xyz);
    out.color = light(vec3<f32>(n.x, -n.z, n.y));
#endif
    return out;
}

// The `clean-edges` mod's samples of the pixel written (all of them
// without it): `shade` sets it, `fragment` hands it on with the view's
// samples (`SAMPLES`, `gs.rs`).
var<private> cover: u32 = 0xFFFFFFFFu;

#ifdef SAMPLES
struct Covered {
    @location(0) colour: vec4<f32>,
    @builtin(sample_mask) mask: u32,
}

@fragment
fn fragment(in: RiderVertexOutput) -> Covered {
    let colour = shade(in);
    return Covered(colour, cover);
}
#else
@fragment
fn fragment(in: RiderVertexOutput) -> @location(0) vec4<f32> {
    return shade(in);
}
#endif

fn shade(in: RiderVertexOutput) -> vec4<f32> {
    if in.outside > 0.0 {
        discard;
    }
    // The texel unrounded (`clean-edges` takes its alpha), then the GS's.
    var texel = textureSample(base_texture, base_sampler, in.uv) * 255.0;
    let duv = vec4<f32>(dpdx(in.uv), dpdy(in.uv));
    if sharp_on() {
        // The `sharp-textures` mod's seam: anisotropic, with its bias
        // (looks.wgsl); the hardware's level either way.
        let g = sharp(duv.xy, duv.zw, vec2<f32>(textureDimensions(base_texture)));
        texel = textureSampleGrad(base_texture, sharp_sampler, in.uv, g.dx, g.dy) * 255.0;
    }
    let t = round(texel);
#ifdef SAMPLES
    // `clean-edges`: the test turns where the rounded alpha passes AREF.
    let a_rate = fwidth(texel.a);
#endif
    let c = in.color;
    // HIGHLIGHT2: (T * C) >> 7 + Av per channel, at most 255; the alpha At.
    let rgb = min(floor(t.rgb * c.rgb / 128.0) + c.a, vec3<f32>(255.0));
    let a = t.a;
    // ATST GREATER: a pixel passes where the alpha is above the reference.
    // One failing is drawn all the same, only without its depth (AFAIL
    // FB_ONLY): the part's first draw keeps the passing pixels, writing their
    // depth, its second (FB_ONLY, `gs.rs`, `fb_only_pipeline`) the failing
    // ones, without; of those, one of alpha 0 would leave the pixel as it
    // was (mode 5 at As 0 is Cd), so it is skipped.
    // With the `clean-edges` mod the test is made per sample (looks.wgsl,
    // `edge_cover`): the first draw writes the samples passing, with their
    // depth, the second the rest, without.
#ifdef FB_ONLY
#ifdef SAMPLES
    if edges_on() {
        let passing = edge_cover(texel.a, params.aref + 0.5, a_rate, u32(#{SAMPLES}));
        if (passing == (1u << u32(#{SAMPLES})) - 1u || a == 0.0) {
            discard;
        }
        cover = ~passing;
    } else if (a > params.aref || a == 0.0) {
        discard;
    }
#else
    if (a > params.aref || a == 0.0) {
        discard;
    }
#endif
#else
#ifdef SAMPLES
    if (edges_on() && params.aref >= 0.0) {
        cover = edge_cover(texel.a, params.aref + 0.5, a_rate, u32(#{SAMPLES}));
        if (cover == 0u) {
            discard;
        }
    } else if (params.aref >= 0.0 && a <= params.aref) {
        discard;
    }
#else
    if (params.aref >= 0.0 && a <= params.aref) {
        discard;
    }
#endif
#endif
    // Blending (ALPHA_1 mode 5) reads alpha 0x80 as 1.0; mode 1 writes Cs.
    return vec4<f32>((rgb / 255.0), select(1.0, a / 128.0, params.blend != 0u));
}
