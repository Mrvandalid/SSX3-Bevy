// Terrain patches with the riders' shadows on them (`gs.rs`,
// `TerrainShadowMaterial`; docs/code/render.md, "Terrain: the extra passes"):
// the patch's GS passes as `gs_terrain.wgsl` draws them (the environment
// pass's too), then for each shadow reaching it the shadow pass: the texel
// taken off the pixel.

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
    @location(5) @interpolate(linear) world_affine: vec4<f32>,
#ifdef PATCH_INDEX
    @location(6) @interpolate(flat) patch_id: u32,
#endif
}

struct TerrainShadowParams {
    clamp: vec4<u32>,
    env: vec4<u32>,
    off: vec4<u32>,
    mask: vec4<u32>,
    texture: array<mat4x4<f32>, 6>,
    // The mipmap's K / 16 (TEX1): x the texture's, y the environment map's;
    // z, w: the hd-textures mod's level offsets for them (0 without; hd.rs).
    lod: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: TerrainShadowParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var lightmap: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var lightmap_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var shadows: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var shadow_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(7) var env_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(8) var env_sampler: sampler;
// The `smooth-lightmaps` mod's tiles: each patch's lightmap rectangle (x, y,
// w, h in UV units, f32 bits) by its index (`looks.rs`; 4 bytes with the mod
// never on).
@group(#{MATERIAL_BIND_GROUP}) @binding(18) var<storage, read> lightmap_rects: array<u32>;

// As `gs_terrain.wgsl`'s.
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
    // The patch as `gs_terrain.wgsl` draws it, past the far plane too.
    if in.past_far > 0.0 {
        discard;
    }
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
    var c = clamp(floor((t.rgb - l.rgb) * l.a / 128.0), vec3<f32>(0.0), vec3<f32>(255.0));
    if params.off.x != 0u {
        c = t.rgb;
    }
    if params.env.x != 0u && params.off.y == 0u {
        let eye = view.world_position * 100.0;
        let a = env_angle(-eye.z);
        let b = env_angle(eye.x);
        let n = vec3<f32>(in.world_normal.x, -in.world_normal.z, in.world_normal.y);
        let qx = n.x * sin(b) + n.z * cos(b);
        let mz = n.z * sin(b) - n.x * cos(b);
        let qy = n.y * sin(a) - mz * cos(a);
        let env_uv = vec2<f32>(qx * 0.5 + 0.5, qy * -0.5 + 0.5);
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
        let ad = select(128.0, t.a, params.env.y != 0u);
        c = min(c + floor(e.rgb * ad / 128.0), vec3<f32>(255.0));
    }
    // The position in game axes and units: Bevy's (x, y, z) m is the game's
    // (x, -z, y) / 100; interpolated affinely, as the GS does the (S, T)
    // routine 364 makes per vertex with Q 1 (the matrix is linear in it).
    let w = in.world_affine;
    let p = vec4<f32>(w.x * 100.0, -w.z * 100.0, w.y * 100.0, 1.0);
    // One 128-texel square per shadow, side by side (the `sharp-shadows`
    // mod's 256 or 512); the grey in one channel.
    let texel = 0.5 / vec2<f32>(textureDimensions(shadows)) * vec2<f32>(6.0, 1.0);
    for (var k = 0u; k < 6u; k++) {
        if (((params.mask.x >> k) & 1u) == 0u) {
            continue;
        }
        // CLAMP_2 both ways: the square's edge texels beyond it.
        let st = clamp((params.texture[k] * p).xy, texel, 1.0 - texel);
        let s = vec3<f32>(round(textureSample(shadows, shadow_sampler, vec2<f32>((f32(k) + st.x) / 6.0, st.y)).r * 255.0));
        // MODULATE by 0x80, then ALPHA_2 mode 8 at As = 0x80: Cd - Cs, held to 0.
        c = max(c - s.rgb, vec3<f32>(0.0));
    }
    return vec4<f32>((c / 255.0), 1.0);
}
