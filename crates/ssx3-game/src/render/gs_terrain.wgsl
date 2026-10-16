// A terrain patch's GS passes (`gs.rs`, `TerrainMaterial`; docs/code/render.md,
// "Terrain lighting" and "Terrain: the extra passes"): the texture, then the
// lightmap blended (Cd - Cs) * As, then for flagged patches the environment
// pass added by the destination alpha.

#import bevy_pbr::mesh_view_bindings::view
#import bevy_pbr::view_transformations::position_world_to_view
#import ssx3::soft_seams::soft_seams
#import ssx3::looks::{Grad, bicubic}
#import ssx3::looks_bindings::{sharp_on, sharp, sharp_sampler, lightmap_filter}
#import ssx3::reflections::reflected

// As `gs_terrain_vertex.wgsl` makes it.
struct TerrainVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) @interpolate(perspective, centroid) past_far: f32,
#ifdef PATCH_INDEX
    @location(6) @interpolate(flat) patch_id: u32,
#endif
}

struct TerrainParams {
    clamp: vec4<u32>,
    env: vec4<u32>,
    // The viewer's switches (`passes.rs`): x the lightmap off, y the
    // environment pass off.
    off: vec4<u32>,
    // The mipmap's K / 16 (TEX1): x the texture's, y the environment map's;
    // z, w: the hd-textures mod's level offsets for them (0 without; hd.rs).
    lod: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: TerrainParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var lightmap: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var lightmap_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var env_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var env_sampler: sampler;
// The `smooth-lightmaps` mod's tiles: each patch's lightmap rectangle (x, y,
// w, h in UV units, f32 bits) by its index (`looks.rs`; 4 bytes with the mod
// never on).
@group(#{MATERIAL_BIND_GROUP}) @binding(18) var<storage, read> lightmap_rects: array<u32>;

// An angle of the environment matrix (`bezier_man_flush` `0x38AEC0`): a
// coordinate of the camera times [gp+0x1368] (-0.0005 rad per cm), kept to
// (-2pi, 2pi) through 1/2pi and 2pi (`0x4A03AC`, `0x4A03B0`), the fraction
// by truncation as the EE's cvt.w.s takes it.
fn env_angle(cm: f32) -> f32 {
    let turns = cm * -0.0005 * 0.15915494;
    return (turns - trunc(turns)) * 6.2831855;
}

// The GS's mipmap level for a pixel `depth` cm away (TEX1 as `tex_register`
// `0x366F08` builds it for a texture with levels: LCM 0, L 0, MMIN 5, trilinear; K
// the texture's own, `params.lod`, from `tex_register_shape` 0x37C400): log2(1/Q) + K, Q the perspective divisor 1/w, w the
// depth; held to the texture's levels.
fn gs_lod(depth: f32, levels: u32, k: f32) -> f32 {
    return clamp(log2(max(depth, 1.0)) + k, 0.0, f32(levels - 1u));
}

@fragment
fn fragment(in: TerrainVertexOutput) -> @location(0) vec4<f32> {
    // The clip test: a triangle with a vertex past the far plane isn't drawn.
    if in.past_far > 0.0 {
        discard;
    }
    // CLAMP_1: a clamped axis keeps its taps inside the texture.
    // The level by the depth (cm), the half texel the coarser of the two
    // blended.
    let depth = -position_world_to_view(in.world_position.xyz).z * 100.0;
    // The coordinates' screen-space rates, for the `sharp-textures` mod.
    let duv = vec4<f32>(dpdx(in.uv), dpdy(in.uv));
    let db = vec4<f32>(dpdx(in.uv_b), dpdy(in.uv_b));
    let dn = mat2x3<f32>(dpdx(in.world_normal), dpdy(in.world_normal));
    let sharpened = sharp_on();
    var lod = gs_lod(depth, textureNumLevels(base_texture), params.lod.x + params.lod.z);
    var g: Grad;
    if sharpened {
        // The mod's seam: the level from the rates (looks.wgsl).
        g = sharp(duv.xy, duv.zw, vec2<f32>(textureDimensions(base_texture)));
        lod = clamp(g.lod, 0.0, f32(textureNumLevels(base_texture) - 1u));
    }
    let size = vec2<f32>(textureDimensions(base_texture, u32(ceil(lod))));
    let half = 0.5 / size;
    let clamped = clamp(in.uv, half, 1.0 - half);
    let uv = select(in.uv, clamped, params.clamp.xy != vec2<u32>(0u));
    var t: vec4<f32>;
    if sharpened {
        t = round(textureSampleGrad(base_texture, sharp_sampler, uv, g.dx, g.dy) * 255.0);
    } else {
        t = round(textureSampleLevel(base_texture, base_sampler, uv, lod) * 255.0);
    }
#ifdef PATCH_INDEX
    // The `soft-seams` mod's seam: the neighbours' textures faded in
    // near the patch's edges (`soft_seams.wgsl`; t as it is with the
    // mod off).
    t = soft_seams(in.patch_id, t, in.uv, in.uv_b, depth, duv, db);
#endif
    // CLAMP_2: the lightmap is clamped both ways.
    let lm_half = 0.5 / vec2<f32>(textureDimensions(lightmap));
    var lm = textureSample(lightmap, lightmap_sampler, clamp(in.uv_b, lm_half, 1.0 - lm_half));
    if lightmap_filter() != 0u {
        // The `smooth-lightmaps` mod's seam: bicubic within the patch's
        // tile (looks.wgsl).
        var lo = vec2<i32>(0);
        var hi = vec2<i32>(textureDimensions(lightmap)) - 1;
#ifdef PATCH_INDEX
        let at = 4u * in.patch_id;
        if at + 3u < arrayLength(&lightmap_rects) {
            let s = vec2<f32>(textureDimensions(lightmap));
            let r0 = vec2<f32>(bitcast<f32>(lightmap_rects[at]), bitcast<f32>(lightmap_rects[at + 1u])) * s;
            let r1 = r0 + vec2<f32>(bitcast<f32>(lightmap_rects[at + 2u]), bitcast<f32>(lightmap_rects[at + 3u])) * s;
            // The rectangle's texels and the gutter around it, which the
            // GS's bilinear reads at its edge.
            lo = max(lo, vec2<i32>(round(r0)) - 1);
            hi = min(hi, vec2<i32>(round(r1)));
        }
#endif
        lm = bicubic(lightmap, in.uv_b, lo, hi, lightmap_filter() == 2u);
    }
    let l = round(lm * 255.0);
    // Pass 1: MODULATE by 0x80 (t * 0x80 >> 7 = t), written as is.
    // Pass 2: ((Cd - Cs) * As >> 7), clamped to 0..255 (COLCLAMP 1); the
    // frame's alpha stays pass 1's, the texture's (context 2's FRAME masks
    // it, `0x382F14`).
    var c = clamp(floor((t.rgb - l.rgb) * l.a / 128.0), vec3<f32>(0.0), vec3<f32>(255.0));
    if params.off.x != 0u {
        c = t.rgb;
    }
    if params.env.x != 0u && params.off.y == 0u {
        // Pass 3 (`bezier_draw_env_pass` `0x38CCB8`, routine 377): the matrix
        // RotY(eye.x) * RotX(eye.y) * clip-to-texture (row vectors; sincos
        // gives (s, c)) applied to (n, 1), n the vertex normal dP/du x dP/dv;
        // only x and y kept, interpolated with Q as the GS does. Here n is
        // interpolated instead, which is the same: the map is linear.
        let eye = view.world_position * 100.0;
        let a = env_angle(-eye.z);
        let b = env_angle(eye.x);
        let n = vec3<f32>(in.world_normal.x, -in.world_normal.z, in.world_normal.y);
        let qx = n.x * sin(b) + n.z * cos(b);
        let mz = n.z * sin(b) - n.x * cos(b);
        let qy = n.y * sin(a) - mz * cos(a);
        let env_uv = vec2<f32>(qx * 0.5 + 0.5, qy * -0.5 + 0.5);
        // CLAMP_2 both ways; MODULATE by 0x80.
        var env_lod = gs_lod(depth, textureNumLevels(env_texture), params.lod.y + params.lod.w);
        var eg: Grad;
        if sharpened {
            // The map's rates: linear in the normal's, as the map is in it.
            let dx = vec2<f32>(dn[0].x, dn[1].x);
            let dy = vec2<f32>(dn[0].y, dn[1].y);
            let dz = vec2<f32>(dn[0].z, dn[1].z);
            let dqx = dx * sin(b) + dy * cos(b);
            let dmz = dy * sin(b) - dx * cos(b);
            let dqy = -dz * sin(a) - dmz * cos(a);
            eg = sharp(vec2<f32>(dqx.x, dqy.x) * vec2<f32>(0.5, -0.5), vec2<f32>(dqx.y, dqy.y) * vec2<f32>(0.5, -0.5), vec2<f32>(textureDimensions(env_texture)));
            env_lod = clamp(eg.lod, 0.0, f32(textureNumLevels(env_texture) - 1u));
        }
        let env_half = 0.5 / vec2<f32>(textureDimensions(env_texture, u32(ceil(env_lod))));
        var e: vec4<f32>;
        if sharpened {
            e = round(textureSampleGrad(env_texture, sharp_sampler, clamp(env_uv, env_half, 1.0 - env_half), eg.dx, eg.dy) * 255.0);
        } else {
            e = round(textureSampleLevel(env_texture, env_sampler, clamp(env_uv, env_half, 1.0 - env_half), env_lod) * 255.0);
        }
        // The `reflections` mod's seam: the map's texel as it is with it off.
        e = reflected(e, in.world_position.xyz, in.world_normal, in.position.xy, env_texture, env_sampler);
        // ALPHA_2 mode 17: Cs * Ad >> 7 + Cd (flag 0x40), or mode 2: Cs + Cd.
        // Ad is the texture's alpha, which the first pass wrote: context 2's
        // FRAME masks the alpha (FBMSK 0xFF000000), so the lightmap pass
        // left it.
        let ad = select(128.0, t.a, params.env.y != 0u);
        c = min(c + floor(e.rgb * ad / 128.0), vec3<f32>(255.0));
    }
    return vec4<f32>((c / 255.0), 1.0);
}
