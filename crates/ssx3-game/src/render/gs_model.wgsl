// A world model's mesh: its texture MODULATEd by the vertex colour, under the
// material's alpha test and blend (`gs.rs`, `ModelMaterial`; docs/code/render.md,
// "Models"). The colour is the instance's own, or on a lit instance the light
// routine's quadratic in the normal. A mesh with the second pass adds its
// environment map ("Models: the environment pass").

#import bevy_pbr::{mesh_functions, view_transformations::{position_world_to_clip, position_world_to_view}}
#import bevy_pbr::mesh_view_bindings::{view, view_transmission_texture}
#import ssx3::looks::{Grad, edge_cover}
#ifndef SKY
#import ssx3::looks_bindings::{sharp_on, sharp, sharp_sampler, edges_on}
#import ssx3::reflections::reflected
#endif

struct ModelParams {
    uv_offset: vec2<f32>,
    aref: f32,
    lit: u32,
    clamp: vec4<u32>,
    light: array<vec4<f32>, 10>,
    // The viewer's switches (`passes.rs`): x 1 hides the model, y 1 leaves
    // out its environment map.
    off: vec4<u32>,
    // x: the second pass's blend (0 none, 1 ALPHA_2 mode 2, 2 mode 17);
    // y: 1 for coordinates from the normals (model flag 2).
    env: vec4<u32>,
    // The centre of the instance's box in the mesh's own space.
    env_centre: vec4<f32>,
    // The mipmap's K / 16 (TEX1): x the texture's, y the environment map's;
    // z, w: the hd-textures mod's level offsets for them (0 without; hd.rs).
    lod: vec4<f32>,
    // x: a faded draw's FIX / 128 (ALPHA_1 mode 11); negative for the
    // material's own blend (As).
    fix: vec4<f32>,
    // x: the material's slot (`dynamic.rs`), holding its offset and light
    // set in place of `uv_offset` and `light`; 0 for none.
    dynamic: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: ModelParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
#ifndef SKY
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var env_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var env_sampler: sampler;
struct ModelSlot {
    uv_offset: vec4<f32>,
    light: array<vec4<f32>, 10>,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(9) var<storage, read> slots: array<ModelSlot>;
#endif

// The texture's offset and the light set's coefficients: the material's
// slot's, if it has one, else its own.
fn uv_offset() -> vec2<f32> {
#ifndef SKY
    if params.dynamic.x != 0u {
        return slots[params.dynamic.x].uv_offset.xy;
    }
#endif
    return params.uv_offset;
}

fn light_coefficient(k: u32) -> vec3<f32> {
#ifndef SKY
    if params.dynamic.x != 0u {
        return slots[params.dynamic.x].light[k].rgb;
    }
#endif
    return params.light[k].rgb;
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
#ifdef VERTEX_COLORS
    @location(5) color: vec4<f32>,
#endif
}

struct ModelVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // The GS's vertex colour, 0-255 a channel: Gouraud, linear on the screen.
    @location(1) @interpolate(linear) color: vec4<f32>,
    // The depth (cm), for the mipmap level.
    @location(2) depth: f32,
    // The second pass's texture coordinates (S and T with Q: perspective
    // correct, as the GS divides ST x Q).
    @location(3) env_uv: vec2<f32>,
    // 1 at a vertex past the far plane, 0 before it: above 0 all over a
    // triangle with such a vertex (taken inside the pixel's coverage), which
    // the kind-3 program doesn't draw (docs/code/render.md, "The clip test").
    @location(4) @interpolate(perspective, centroid) past_far: f32,
    // The `reflections` mod's: the place (m) and the normal as the map's
    // coordinates take it, in world axes (zero without normals).
    @location(5) world_position: vec3<f32>,
    @location(6) world_normal: vec3<f32>,
}

// The kind-3 program's light routine (VU pair 279, the set scaled by 128 by
// routine 1070): c0 + c1 x² + c2 y² + c3 z² + c4 xy + c5 zx + c6 yz + c7 x +
// c8 y + c9 z, in that order, clamped to 0-255 and truncated; alpha 128.
fn light(n: vec3<f32>) -> vec4<f32> {
    let t = array<f32, 10>(1.0, n.x * n.x, n.y * n.y, n.z * n.z, n.x * n.y, n.z * n.x, n.y * n.z, n.x, n.y, n.z);
    var sum = vec3<f32>(0.0);
    for (var k = 0u; k < 10u; k++) {
        sum = sum + light_coefficient(k) * 128.0 * t[k];
    }
    return vec4<f32>(trunc(clamp(sum, vec3<f32>(0.0), vec3<f32>(255.0))), 128.0);
}

// The environment map's coordinates for a normal in world axes (Bevy's), as
// the second pass's routine 413 makes them through the matrix
// `gfx_draw_model` (0x37DD78, model flag 2) sends to VU 10-13: the object's
// rotation, the camera's world-to-view rotation V (X right, Y up, Z forward),
// then R, which turns the map to face the camera from the box's centre c,
// then the clip-to-texture matrix 0x504160 (S = x/2 + 1/2, T = -y/2 + 1/2).
// With d = -(c through V), a = (0, d.y, d.z) and b = (d.x, 0, d.z)
// normalised, R's rows are (b.z, 0, -b.x), (a.y b.x, a.z, a.y b.z),
// (a.z b.x, -a.y, a.z b.z) (row vectors).
fn env_coordinates(n_world: vec3<f32>, centre_world: vec3<f32>) -> vec2<f32> {
    // Bevy's view space looks down -Z, the game's down +Z.
    let nb = (view.view_from_world * vec4<f32>(n_world, 0.0)).xyz;
    let n = vec3<f32>(nb.x, nb.y, -nb.z);
    let cb = (view.view_from_world * vec4<f32>(centre_world, 1.0)).xyz;
    let d = -vec3<f32>(cb.x, cb.y, -cb.z);
    let a = vec2<f32>(d.y, d.z) * inverseSqrt(d.y * d.y + d.z * d.z);
    let b = vec2<f32>(d.x, d.z) * inverseSqrt(d.x * d.x + d.z * d.z);
    let rx = n.x * b.y + n.y * a.x * b.x + n.z * a.y * b.x;
    let ry = n.y * a.y - n.z * a.x;
    // The routine keeps them as 12-bit fixed point (FTOI12, truncated toward
    // zero) for 1644 to read back (ITOF12) and multiply by Q.
    return trunc(vec2<f32>(rx * 0.5 + 0.5, ry * -0.5 + 0.5) * 4096.0) / 4096.0;
}

@vertex
fn vertex(vertex: Vertex) -> ModelVertexOutput {
    var out: ModelVertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.position = position_world_to_clip(world.xyz);
    out.world_position = world.xyz;
    out.depth = -position_world_to_view(world.xyz).z * 100.0;
    // Past the far plane: the clip's depth below 0 (Bevy's depth is
    // reversed, 0 at the far plane; `projection.rs`).
    out.past_far = select(0.0, 1.0, out.position.z < 0.0);
#ifdef SKY
    // The sky at the far plane (reversed depth: 0), drawn only where the
    // depth is still cleared (`gs.rs`, `SkyMaterial`).
    out.position.z = 0.0;
#endif
#ifdef VERTEX_UVS_A
    out.uv = vertex.uv;
#endif
    // Without coordinates of its own the map takes the mesh's, as the first
    // pass left them (routine 369 copies nothing).
    out.env_uv = out.uv + uv_offset();
    out.color = vec4<f32>(128.0);
#ifdef VERTEX_COLORS
    out.color = round(vertex.color * 255.0);
#endif
#ifdef VERTEX_NORMALS
    // The normal turned by the instance's rotation, without its scale (the
    // 3 x 3 at VU 25-27; the environment matrix's rotation rows), into world
    // axes, not renormalised.
    let m = mat3x3<f32>(world_from_local[0].xyz, world_from_local[1].xyz, world_from_local[2].xyz);
    let n = m * vertex.normal / length(world_from_local[0].xyz);
    out.world_normal = n;
    if (params.lit != 0u) {
        // In game axes: Bevy's (x, y, z) is the game's (x, z, -y).
        out.color = light(vec3<f32>(n.x, -n.z, n.y));
    }
    if (params.env.y != 0u) {
        let centre = select((world_from_local * params.env_centre).xyz, params.env_centre.xyz, params.env.z != 0u);
        out.env_uv = env_coordinates(n, centre);
    }
#endif
    return out;
}

// The GS's mipmap level for a pixel `depth` cm away (TEX1 as `tex_register`
// `0x366F08` builds it for a texture with levels: LCM 0, L 0, MMIN 5, trilinear; K
// the texture's own, `params.lod`, from `tex_register_shape` 0x37C400): log2(1/Q) + K, Q the perspective divisor 1/w, w the
// depth; held to the texture's levels.
fn gs_lod(depth: f32, levels: u32, k: f32) -> f32 {
    return clamp(log2(max(depth, 1.0)) + k, 0.0, f32(levels - 1u));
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
fn fragment(in: ModelVertexOutput) -> Covered {
    let colour = shade(in);
    return Covered(colour, cover);
}
#else
@fragment
fn fragment(in: ModelVertexOutput) -> @location(0) vec4<f32> {
    return shade(in);
}
#endif

fn shade(in: ModelVertexOutput) -> vec4<f32> {
    if params.off.x != 0u || in.past_far > 0.0 {
        discard;
    }
    var uv = in.uv + uv_offset();
    // The coordinates' screen-space rates, for the `sharp-textures` mod (the
    // offset is the same over the mesh).
    let duv = vec4<f32>(dpdx(in.uv), dpdy(in.uv));
    let denv = vec4<f32>(dpdx(in.env_uv), dpdy(in.env_uv));
#ifdef SKY
    let sharpened = false;
#else
    let sharpened = sharp_on();
#endif
    // CLAMP_1: a clamped axis keeps its taps inside the texture.
    var lod = gs_lod(in.depth, textureNumLevels(base_texture), params.lod.x + params.lod.z);
    var g: Grad;
#ifndef SKY
    if sharpened {
        // The mod's seam: the level from the rates (looks.wgsl).
        g = sharp(duv.xy, duv.zw, vec2<f32>(textureDimensions(base_texture)));
        lod = clamp(g.lod, 0.0, f32(textureNumLevels(base_texture) - 1u));
    }
#endif
    let half = 0.5 / vec2<f32>(textureDimensions(base_texture, u32(ceil(lod))));
    uv = select(uv, clamp(uv, half, 1.0 - half), params.clamp.xy != vec2<u32>(0u));
    // The texel unrounded (`clean-edges` takes its alpha), then the GS's.
    var texel: vec4<f32>;
#ifndef SKY
    if sharpened {
        texel = textureSampleGrad(base_texture, sharp_sampler, uv, g.dx, g.dy) * 255.0;
    } else {
        texel = textureSampleLevel(base_texture, base_sampler, uv, lod) * 255.0;
    }
#else
    texel = textureSampleLevel(base_texture, base_sampler, uv, lod) * 255.0;
#endif
    let t = round(texel);
    let c = in.color;
    // MODULATE: (T * C) >> 7 per channel, at most 255.
    let rgb = min(floor(t.rgb * c.rgb / 128.0), vec3<f32>(255.0));
    let a = min(floor(t.a * c.a / 128.0), 255.0);
#ifdef SAMPLES
    // `clean-edges`: the alpha before the GS's rounding, and its change
    // across the pixel; the test turns where the floored alpha passes AREF.
    let a_smooth = texel.a * c.a / 128.0;
    let a_rate = fwidth(a_smooth);
#endif
    // The second pass, in context 2 right after each batch's first: the map
    // MODULATEd by the same vertex colours (routine 1644 rewrites only ST),
    // added (ALPHA_2 mode 2) or added by the alpha the first pass left in
    // the frame, this pixel's own (mode 17: context 2's FRAME masks the
    // alpha), under COLCLAMP 1.
    var e = vec3<f32>(0.0);
    // The second pass's own alpha (TEST_2): the map's, MODULATEd.
    var ea = 0.0;
#ifndef SKY
    if params.env.x != 0u && params.off.y == 0u {
        // CLAMP_2 both ways; the level by the depth, as the first's.
        var env_lod = gs_lod(in.depth, textureNumLevels(env_texture), params.lod.y + params.lod.w);
        var eg: Grad;
        if sharpened {
            eg = sharp(denv.xy, denv.zw, vec2<f32>(textureDimensions(env_texture)));
            env_lod = clamp(eg.lod, 0.0, f32(textureNumLevels(env_texture) - 1u));
        }
        let env_half = 0.5 / vec2<f32>(textureDimensions(env_texture, u32(ceil(env_lod))));
        var s: vec4<f32>;
        if sharpened {
            s = round(textureSampleGrad(env_texture, sharp_sampler, clamp(in.env_uv, env_half, 1.0 - env_half), eg.dx, eg.dy) * 255.0);
        } else {
            s = round(textureSampleLevel(env_texture, env_sampler, clamp(in.env_uv, env_half, 1.0 - env_half), env_lod) * 255.0);
        }
        // The `reflections` mod's seam: the map's texel as it is with it off.
        s = reflected(s, in.world_position, in.world_normal, in.position.xy, env_texture, env_sampler);
        e = min(floor(s.rgb * c.rgb / 128.0), vec3<f32>(255.0));
        ea = min(floor(s.a * c.a / 128.0), 255.0);
        if params.env.x == 2u {
            e = floor(e * a / 128.0);
        }
    }
#endif
#ifdef ENV_DEPTH
    // The second pass's depth (`gs.rs`, `ModelMaterial::env_depth`): written
    // where the map's alpha passes the test (ATST GREATER, TEST_2 as TEST_1).
    if (ea <= params.aref) {
        discard;
    }
    return vec4<f32>(0.0);
#else
#ifdef ENV_PASS
    // A blended mesh's map, its own draw (`gs.rs`, `ModelMaterial::env_pass`):
    // added to the frame's values the blend left, on every pixel.
    return vec4<f32>(e / 255.0, 0.0);
#else
#ifdef PREMULTIPLIED
    // A blended mesh's map is its env pass's.
    e = vec3<f32>(0.0);
#endif
    // ATST GREATER: a pixel passes where the alpha is above the reference.
    // One failing is drawn all the same, only without its depth (AFAIL
    // FB_ONLY): the mesh's first draw keeps the passing pixels, writing their
    // depth, its second (FB_ONLY, `gs.rs`, `fb_only_pipeline`) the failing
    // ones, without; of those, one of alpha 0 would leave the pixel as it
    // was (mode 5 at As 0 is Cd), so it is skipped unless a map is added.
    // The sky writes no depth, so it draws every pixel.
    // With the `clean-edges` mod the test is made per sample (looks.wgsl,
    // `edge_cover`): the first draw writes the samples passing, with their
    // depth, the second the rest, without.
#ifdef FB_ONLY
#ifdef SAMPLES
    if edges_on() {
        let passing = edge_cover(a_smooth, params.aref + 1.0, a_rate, u32(#{SAMPLES}));
        if (passing == (1u << u32(#{SAMPLES})) - 1u || (a == 0.0 && params.fix.x < 0.0 && all(e == vec3<f32>(0.0)))) {
            discard;
        }
        cover = ~passing;
    } else if (a > params.aref || (a == 0.0 && params.fix.x < 0.0 && all(e == vec3<f32>(0.0)))) {
        discard;
    }
#else
    if (a > params.aref || (a == 0.0 && params.fix.x < 0.0 && all(e == vec3<f32>(0.0)))) {
        discard;
    }
#endif
#else
#ifndef SKY
#ifndef CARRY
    // (The carry's draw takes the failing pixels too: they blend alike.)
#ifdef SAMPLES
    if (edges_on() && params.aref >= 0.0) {
        cover = edge_cover(a_smooth, params.aref + 1.0, a_rate, u32(#{SAMPLES}));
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
#endif
#endif
#ifdef PREMULTIPLIED
    // Mode 5 (As) or a faded draw's mode 11 (FIX), 0x80 being 1.0: up to
    // 1, T x f + E over Cd x (1 - f); past it the blend carries past the
    // source, Cs x f - Cd x (f - 1), which the carry's draw makes from a
    // copy of the frame (`gs.rs`, `ModelMaterial::carry`; `gs_frame.rs`):
    // here such a pixel leaves the frame as it was, its depth written.
    let f = select(a / 128.0, params.fix.x, params.fix.x >= 0.0);
#ifdef CARRY
    if (f <= 1.0) {
        discard;
    }
    // The GS's blend on the frame's integers: (Cs - Cd) x C >> 7 + Cd, the
    // shift an arithmetic one (floor), held to 0-255 (COLCLAMP).
    let cd = round(textureLoad(view_transmission_texture, vec2<i32>(floor(in.position.xy)), 0).rgb * 255.0);
    let cv = clamp(cd + floor((rgb - cd) * round(f * 128.0) / 128.0), vec3<f32>(0.0), vec3<f32>(255.0));
    return vec4<f32>(cv / 255.0, 1.0);
#else
    if (f > 1.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>((rgb / 255.0) * f + (e / 255.0), f);
#endif
#else
    // Blending reads alpha 0x80 as 1.0.
    return vec4<f32>((min(rgb + e, vec3<f32>(255.0)) / 255.0), a / 128.0);
#endif
#endif
#endif
}
