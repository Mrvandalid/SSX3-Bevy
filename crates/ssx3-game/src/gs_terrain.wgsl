// A terrain patch's GS passes (`gs.rs`, `TerrainMaterial`; docs/code/render.md,
// "Terrain lighting" and "Terrain: the extra passes"): the texture, then the
// lightmap blended (Cd - Cs) * As, then for flagged patches the environment
// pass added by the destination alpha.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

struct TerrainParams {
    clamp: vec4<u32>,
    env: vec4<u32>,
    // The viewer's switches (`passes.rs`): x the lightmap off, y the
    // environment pass off.
    off: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: TerrainParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var lightmap: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var lightmap_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var env_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var env_sampler: sampler;

// The 8-bit value the frame buffer would hold, as linear light for Bevy's
// sRGB target (which encodes it back to the same value).
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// An angle of the environment matrix (`bezier_man_flush` `0x38AEC0`): a
// coordinate of the camera times [gp+0x1368] (-0.0005 rad per cm), kept to
// (-2pi, 2pi) through 1/2pi and 2pi (`0x4A03AC`, `0x4A03B0`), the fraction
// by truncation as the EE's cvt.w.s takes it.
fn env_angle(cm: f32) -> f32 {
    let turns = cm * -0.0005 * 0.15915494;
    return (turns - trunc(turns)) * 6.2831855;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // CLAMP_1: a clamped axis keeps its taps inside the texture.
    let size = vec2<f32>(textureDimensions(base_texture));
    let half = 0.5 / size;
    let clamped = clamp(in.uv, half, 1.0 - half);
    let uv = select(in.uv, clamped, params.clamp.xy != vec2<u32>(0u));
    let t = round(textureSample(base_texture, base_sampler, uv) * 255.0);
    // CLAMP_2: the lightmap is clamped both ways.
    let lm_half = 0.5 / vec2<f32>(textureDimensions(lightmap));
    let l = round(textureSample(lightmap, lightmap_sampler, clamp(in.uv_b, lm_half, 1.0 - lm_half)) * 255.0);
    // Pass 1: MODULATE by 0x80 (t * 0x80 >> 7 = t), written as is.
    // Pass 2: ((Cd - Cs) * As >> 7), clamped to 0..255 (COLCLAMP 1); the
    // frame's alpha becomes As, the lightmap's (alpha isn't blended).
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
        let env_half = 0.5 / vec2<f32>(textureDimensions(env_texture));
        let e = round(textureSample(env_texture, env_sampler, clamp(env_uv, env_half, 1.0 - env_half)) * 255.0);
        // ALPHA_2 mode 17: Cs * Ad >> 7 + Cd (flag 0x40), or mode 2: Cs + Cd.
        let ad = select(128.0, l.a, params.env.y != 0u);
        c = min(c + floor(e.rgb * ad / 128.0), vec3<f32>(255.0));
    }
    return vec4<f32>(to_linear(c / 255.0), 1.0);
}
