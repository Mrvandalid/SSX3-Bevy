// The `soft-seams` mod (docs/mods.md; `soft_seams.rs`, `ssx3_mods::soft_seams`):
// a terrain patch's texel faded toward its neighbours' textures near its
// edges and corners. Imported by `gs_terrain.wgsl` and
// `gs_terrain_shadow.wgsl`, which bind these at 9 to 14. With the mod off
// the table's first word is 0 and the texel is returned as it is.

#define_import_path ssx3::soft_seams

#import ssx3::looks::{Grad, sharp_hold}
#import ssx3::looks_bindings::{sharp_on, sharp, sharp_sampler}

// The table (`ssx3_mods::soft_seams::table`): words 0..4 on, the width's
// bits, where the layers start, and 1 when the neighbours are sampled with
// their own mappings carried over; then 73 words a patch (its lightmap
// rectangle x, y, w, h; its neighbours' layers, two u16 to a word: edges
// v = 0, u = 1, v = 1, u = 0, then corners P00, P10, P01, P11; 0xFFFF none;
// then each neighbour's mapping carried over the patch, its UVs at the
// patch's corners P00, P10, P01, P11; then the marks' word: bit 0 the
// patch's own marks keep their full weight, bit 8 + k neighbour k's marks
// give theirs to the patch's own, bits 16..24 the spread above which the
// patch's own texel is a mark); then 2 words a layer (its K / 16; its
// array, levels, place, and from bit 24 the spread above which its texel
// is a mark).
@group(#{MATERIAL_BIND_GROUP}) @binding(9) var<storage, read> seams: array<u32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(10) var seam_array_0: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(11) var seam_array_1: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(12) var seam_array_2: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(13) var seam_array_3: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(14) var seam_sampler: sampler;

const NONE: u32 = 0xFFFFu;

// Neighbour slot `k` (0..8) of the patch whose words start at `r`.
fn seam_slot(r: u32, k: u32) -> u32 {
    return (seams[r + 4u + k / 2u] >> (16u * (k & 1u))) & 0xFFFFu;
}

// The coordinates neighbour slot `k` is sampled at, at (pu, pv) on the
// patch: its mapping carried over (bilinear over the patch's corners, as
// the patch's own UVs are) with `neighbour_mapping`, else the patch's own.
fn seam_uv(r: u32, k: u32, uv: vec2<f32>, pu: f32, pv: f32) -> vec2<f32> {
    if seams[3] == 0u {
        return uv;
    }
    let m = r + 8u + 8u * k;
    let c00 = vec2<f32>(bitcast<f32>(seams[m]), bitcast<f32>(seams[m + 1u]));
    let c10 = vec2<f32>(bitcast<f32>(seams[m + 2u]), bitcast<f32>(seams[m + 3u]));
    let c01 = vec2<f32>(bitcast<f32>(seams[m + 4u]), bitcast<f32>(seams[m + 5u]));
    let c11 = vec2<f32>(bitcast<f32>(seams[m + 6u]), bitcast<f32>(seams[m + 7u]));
    return mix(mix(c00, c10, pu), mix(c01, c11, pu), pv);
}

// The `sharp-textures` mod's rates of neighbour slot `k`'s coordinates, a
// pixel across (xy) and down (zw): the patch's own `duv` without a carried
// mapping, else the carried bilinear's, through (pu, pv), whose rates are
// the lightmap coordinates' `db` over the rectangle `rect`.
fn seam_rates(r: u32, k: u32, duv: vec4<f32>, db: vec4<f32>, rect: vec4<f32>, pu: f32, pv: f32) -> vec4<f32> {
    if seams[3] == 0u {
        return duv;
    }
    let m = r + 8u + 8u * k;
    let c00 = vec2<f32>(bitcast<f32>(seams[m]), bitcast<f32>(seams[m + 1u]));
    let c10 = vec2<f32>(bitcast<f32>(seams[m + 2u]), bitcast<f32>(seams[m + 3u]));
    let c01 = vec2<f32>(bitcast<f32>(seams[m + 4u]), bitcast<f32>(seams[m + 5u]));
    let c11 = vec2<f32>(bitcast<f32>(seams[m + 6u]), bitcast<f32>(seams[m + 7u]));
    let along_u = mix(c10 - c00, c11 - c01, pv);
    let along_v = mix(c01, c11, pu) - mix(c00, c10, pu);
    // `Patch::lightmap_uv`: pu from the coordinates' y over h, pv from x over w.
    let dpu = vec2<f32>(db.y, db.w) / rect.w;
    let dpv = vec2<f32>(db.x, db.z) / rect.z;
    return vec4<f32>(along_u * dpu.x + along_v * dpv.x, along_u * dpu.y + along_v * dpv.y);
}

// Layer `id`'s texel at `uv`, at the GS's level for `depth` cm from its own
// K and levels (as `gs_lod`), on the GS's 0..255 integers.
//
// With the `sharp-textures` mod, at the level and anisotropy the rates `d`
// give (`looks.wgsl`), held to the layer's own levels.
fn seam_texel(id: u32, uv: vec2<f32>, depth: f32, d: vec4<f32>) -> vec4<f32> {
    let at = seams[2] + 2u * id;
    let k = bitcast<f32>(seams[at]);
    let info = seams[at + 1u];
    let levels = (info >> 4u) & 15u;
    let layer = (info >> 8u) & 0xFFFFu;
    var t: vec4<f32>;
    if sharp_on() {
        var size: vec2<u32>;
        switch info & 15u {
            case 0u: { size = textureDimensions(seam_array_0); }
            case 1u: { size = textureDimensions(seam_array_1); }
            case 2u: { size = textureDimensions(seam_array_2); }
            default: { size = textureDimensions(seam_array_3); }
        }
        let g = sharp_hold(sharp(d.xy, d.zw, vec2<f32>(size)), levels);
        switch info & 15u {
            case 0u: { t = textureSampleGrad(seam_array_0, sharp_sampler, uv, layer, g.dx, g.dy); }
            case 1u: { t = textureSampleGrad(seam_array_1, sharp_sampler, uv, layer, g.dx, g.dy); }
            case 2u: { t = textureSampleGrad(seam_array_2, sharp_sampler, uv, layer, g.dx, g.dy); }
            default: { t = textureSampleGrad(seam_array_3, sharp_sampler, uv, layer, g.dx, g.dy); }
        }
        return round(t * 255.0);
    }
    let lod = clamp(log2(max(depth, 1.0)) + k, 0.0, f32(levels - 1u));
    switch info & 15u {
        case 0u: { t = textureSampleLevel(seam_array_0, seam_sampler, uv, layer, lod); }
        case 1u: { t = textureSampleLevel(seam_array_1, seam_sampler, uv, layer, lod); }
        case 2u: { t = textureSampleLevel(seam_array_2, seam_sampler, uv, layer, lod); }
        default: { t = textureSampleLevel(seam_array_3, seam_sampler, uv, layer, lod); }
    }
    return round(t * 255.0);
}

// Whether a texel (0..255) is part of a mark: its colour channels' spread
// above `limit` (`ssx3_mods::soft_seams::mark_spread`).
fn seam_mark(t: vec4<f32>, limit: u32) -> bool {
    return max(t.r, max(t.g, t.b)) - min(t.r, min(t.g, t.b)) > f32(limit);
}

// Layer `id`'s mark spread.
fn seam_limit(id: u32) -> u32 {
    return seams[seams[2] + 2u * id + 1u] >> 24u;
}

// The texel `t` (0..255) of patch `patch_id` at texture coordinates `uv` and
// lightmap coordinates `uv_b` (their rates a pixel `duv`, `db`), `depth` cm away, faded toward its
// neighbours' (`ssx3_mods::soft_seams`, *The weights*): the colour rounded
// to the GS's integers, the alpha the patch's own.
fn soft_seams(patch_id: u32, t: vec4<f32>, uv: vec2<f32>, uv_b: vec2<f32>, depth: f32, duv: vec4<f32>, db: vec4<f32>) -> vec4<f32> {
    if seams[0] == 0u {
        return t;
    }
    let r = 4u + 73u * patch_id;
    let marks = seams[r + 72u];
    // A marked patch's own marks keep their full weight.
    if (marks & 1u) != 0u && seam_mark(t, (marks >> 16u) & 0xFFu) {
        return t;
    }
    let rect = vec4<f32>(bitcast<f32>(seams[r]), bitcast<f32>(seams[r + 1u]), bitcast<f32>(seams[r + 2u]), bitcast<f32>(seams[r + 3u]));
    // `Patch::lightmap_uv`: (x + v w, y + u h).
    let pu = clamp((uv_b.y - rect.y) / rect.w, 0.0, 1.0);
    let pv = clamp((uv_b.x - rect.x) / rect.z, 0.0, 1.0);
    let width = bitcast<f32>(seams[1]);
    let fu = 0.5 * (1.0 - smoothstep(0.0, width, min(pu, 1.0 - pu)));
    let fv = 0.5 * (1.0 - smoothstep(0.0, width, min(pv, 1.0 - pv)));
    if fu <= 0.0 && fv <= 0.0 {
        return t;
    }
    let high_u = pu >= 0.5;
    let high_v = pv >= 0.5;
    let su = select(3u, 1u, high_u);
    let sv = select(0u, 2u, high_v);
    let sd = 4u + select(0u, 1u, high_u) + select(0u, 2u, high_v);
    let nu = seam_slot(r, su);
    let nv = seam_slot(r, sv);
    let nd = seam_slot(r, sd);
    var tu = t;
    var tv = t;
    var td = t;
    if fu > 0.0 && nu != NONE {
        tu = seam_texel(nu, seam_uv(r, su, uv, pu, pv), depth, seam_rates(r, su, duv, db, rect, pu, pv));
    }
    if fv > 0.0 && nv != NONE {
        tv = seam_texel(nv, seam_uv(r, sv, uv, pu, pv), depth, seam_rates(r, sv, duv, db, rect, pu, pv));
    }
    if fu > 0.0 && fv > 0.0 && nd != NONE {
        td = seam_texel(nd, seam_uv(r, sd, uv, pu, pv), depth, seam_rates(r, sd, duv, db, rect, pu, pv));
    }
    // A masked neighbour's coloured texel gives its weight to the patch's
    // own (a marked texture's marks never fade in).
    var wo = (1.0 - fu) * (1.0 - fv);
    var wu = fu * (1.0 - fv);
    var wv = (1.0 - fu) * fv;
    var wd = fu * fv;
    if (marks & (256u << su)) != 0u && seam_mark(tu, seam_limit(nu)) {
        wo += wu;
        wu = 0.0;
    }
    if (marks & (256u << sv)) != 0u && seam_mark(tv, seam_limit(nv)) {
        wo += wv;
        wv = 0.0;
    }
    if (marks & (256u << sd)) != 0u && seam_mark(td, seam_limit(nd)) {
        wo += wd;
        wd = 0.0;
    }
    // The colour only: the alpha stays the patch's own, the environment
    // pass's mask (the kickers' low alpha keeps their shine faint; a
    // neighbour's would wash it out to white up to the edge).
    let c = round(t.rgb * wo + tu.rgb * wu + tv.rgb * wv + td.rgb * wd);
    return vec4<f32>(c, t.a);
}
