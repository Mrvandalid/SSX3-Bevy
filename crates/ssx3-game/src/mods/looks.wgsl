// The presentation mods' sampling (docs/mods.md; `looks.rs`): what
// `sharp-textures` and `smooth-lightmaps` change in how a texel is taken.
// Plain functions; the bindings are `looks_bindings.wgsl`'s (the materials')
// or the pass's own (`gs_layer7.wgsl`).

#define_import_path ssx3::looks

// A texture's gradients for `textureSampleGrad` (UV units a pixel), and the
// level the hardware takes from them.
struct Grad {
    dx: vec2<f32>,
    dy: vec2<f32>,
    // log2 of the footprint's shorter axis in level-0 texels.
    lod: f32,
}

// `sharp-textures`: the coordinates' screen-space gradients `dx`, `dy` for a
// texture of `size` texels (its first level), the shorter lengthened so that
// the longer is at most `aniso` times it (the sampler's 16× then takes at
// most `aniso` taps, at the shorter's level; 1 is plain trilinear), both
// scaled by 2^`bias`.
fn sharp_grad(dx: vec2<f32>, dy: vec2<f32>, size: vec2<f32>, aniso: f32, bias: f32) -> Grad {
    let tx = dx * size;
    let ty = dy * size;
    let lx = length(tx);
    let ly = length(ty);
    let major = max(lx, ly);
    let least = major / aniso;
    var gx = dx;
    var gy = dy;
    var minor = min(lx, ly);
    if minor < least {
        // Along the shorter's own direction, or across the longer when the
        // shorter has none.
        if lx >= ly {
            let dir = select(vec2<f32>(-tx.y, tx.x) / major, ty / ly, ly > 0.0);
            gy = dir * least / size;
        } else {
            let dir = select(vec2<f32>(-ty.y, ty.x) / major, tx / lx, lx > 0.0);
            gx = dir * least / size;
        }
        minor = least;
    }
    let s = exp2(bias);
    return Grad(gx * s, gy * s, log2(max(minor * s, 1e-20)));
}

// The gradients held to a texture's `levels` (the GS's clamp to MXL), for
// an image with more levels than are its own (`soft-seams`' arrays).
fn sharp_hold(g: Grad, levels: u32) -> Grad {
    let top = f32(levels - 1u);
    if g.lod <= top {
        return g;
    }
    let s = exp2(top - g.lod);
    return Grad(g.dx * s, g.dy * s, top);
}

// The four texels' weights around a sample `f` (0..1) past the second: the
// cubic B-spline's or Catmull-Rom's (`ssx3_mods::smooth_lightmaps::weights`).
fn cubic_weights(f: f32, catmull: bool) -> vec4<f32> {
    if catmull {
        return vec4<f32>(f * (-0.5 + f * (1.0 - 0.5 * f)), 1.0 + f * f * (-2.5 + 1.5 * f), f * (0.5 + f * (2.0 - 1.5 * f)), f * f * (-0.5 + 0.5 * f));
    }
    let g = 1.0 - f;
    return vec4<f32>(g * g * g / 6.0, (4.0 + f * f * (3.0 * f - 6.0)) / 6.0, (1.0 + 3.0 * f + 3.0 * f * f - 3.0 * f * f * f) / 6.0, f * f * f / 6.0);
}

// `smooth-lightmaps`: the lightmap `lm` at `uv` from its 16 nearest texels,
// each held to `lo`..`hi` (the patch's tile and the texture, as CLAMP_2
// holds the bilinear's), weighted bicubically; 0..1.
fn bicubic(lm: texture_2d<f32>, uv: vec2<f32>, lo: vec2<i32>, hi: vec2<i32>, catmull: bool) -> vec4<f32> {
    let p = uv * vec2<f32>(textureDimensions(lm)) - 0.5;
    let i = vec2<i32>(floor(p));
    let f = p - floor(p);
    let wx = cubic_weights(f.x, catmull);
    let wy = cubic_weights(f.y, catmull);
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < 4; y++) {
        let ty = clamp(i.y - 1 + y, lo.y, hi.y);
        var row = vec4<f32>(0.0);
        for (var x = 0; x < 4; x++) {
            row += textureLoad(lm, vec2<i32>(clamp(i.x - 1 + x, lo.x, hi.x), ty), 0) * wx[x];
        }
        sum += row * wy[y];
    }
    return clamp(sum, vec4<f32>(0.0), vec4<f32>(1.0));
}

// `clean-edges` (`ssx3_mods::clean_edges`): the samples of `n` that pass
// the alpha test, as the sample mask's lowest bits: the alpha `a` (0-255,
// unrounded) sharpened around the threshold `t` into a ramp one pixel wide
// (`w`, the alpha's `fwidth`), its value the share of samples covered.
fn edge_cover(a: f32, t: f32, w: f32, n: u32) -> u32 {
    let c = clamp((a - t) / max(w, 1.0e-4) + 0.5, 0.0, 1.0);
    let k = u32(round(c * f32(n)));
    return select((1u << k) - 1u, 0xFFFFFFFFu, k >= 32u);
}
