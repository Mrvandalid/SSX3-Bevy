// Terrain patches with the riders' shadows on them (`gs.rs`,
// `TerrainShadowMaterial`; docs/code/render.md, "Terrain: the extra passes"):
// the patch's two GS passes as `gs_terrain.wgsl` draws them, then for each
// shadow reaching it the shadow pass: the texel taken off the pixel.

#import bevy_pbr::forward_io::VertexOutput

struct TerrainShadowParams {
    clamp: vec4<u32>,
    mask: vec4<u32>,
    texture: array<mat4x4<f32>, 6>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: TerrainShadowParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var lightmap: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var lightmap_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var shadows: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var shadow_sampler: sampler;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // The patch as `gs_terrain.wgsl` draws it.
    let size = vec2<f32>(textureDimensions(base_texture));
    let half = 0.5 / size;
    let clamped = clamp(in.uv, half, 1.0 - half);
    let uv = select(in.uv, clamped, params.clamp.xy != vec2<u32>(0u));
    let t = round(textureSample(base_texture, base_sampler, uv) * 255.0);
    let lm_half = 0.5 / vec2<f32>(textureDimensions(lightmap));
    let l = round(textureSample(lightmap, lightmap_sampler, clamp(in.uv_b, lm_half, 1.0 - lm_half)) * 255.0);
    var c = clamp(floor((t.rgb - l.rgb) * l.a / 128.0), vec3<f32>(0.0), vec3<f32>(255.0));
    // The position in game axes and units: Bevy's (x, y, z) m is the game's
    // (x, -z, y) / 100.
    let p = vec4<f32>(in.world_position.x * 100.0, -in.world_position.z * 100.0, in.world_position.y * 100.0, 1.0);
    // One 128-texel square per shadow, side by side.
    let texel = 0.5 / vec2<f32>(textureDimensions(shadows)) * vec2<f32>(6.0, 1.0);
    for (var k = 0u; k < 6u; k++) {
        if (((params.mask.x >> k) & 1u) == 0u) {
            continue;
        }
        // CLAMP_2 both ways: the square's edge texels beyond it.
        let st = clamp((params.texture[k] * p).xy, texel, 1.0 - texel);
        let s = round(textureSample(shadows, shadow_sampler, vec2<f32>((f32(k) + st.x) / 6.0, st.y)) * 255.0);
        // MODULATE by 0x80, then ALPHA_2 mode 8 at As = 0x80: Cd - Cs, held to 0.
        c = max(c - s.rgb, vec3<f32>(0.0));
    }
    return vec4<f32>(to_linear(c / 255.0), 1.0);
}
