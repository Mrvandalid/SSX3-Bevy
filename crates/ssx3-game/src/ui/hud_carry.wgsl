// A HUD quad past alpha 1, one of its three passes (`ui/hud_carry.rs`).
// Everything in the frame's own values (the GS's gamma space): the texel
// back to its stored sRGB value, × the quad's colour.

#import bevy_sprite::mesh2d_vertex_output::VertexOutput
#ifdef SRGB_OUTPUT
#import bevy_render::color_operations::linear_to_srgb
#endif

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> colour: vec4<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var tex: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var tex_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var<uniform> pass_: vec4<u32>;

// sRGB to linear (as Bevy's `Color::to_linear`), for a frame composited
// in linear values.
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    let t = textureSample(tex, tex_sampler, mesh.uv);
#ifdef SRGB_OUTPUT
    let texel = linear_to_srgb(t.rgb);
#else
    let texel = t.rgb;
#endif
    // Cs = the texel × the vertex colour (1 the GS's 0x80); As = At × Av,
    // Av at most 0xFF (255/128).
    let cs = texel * min(colour.rgb, vec3<f32>(1.0));
    let a = t.a * clamp(colour.a, 0.0, 255.0 / 128.0);
    var out: vec4<f32>;
    if pass_.x == 0u {
        if a > 1.0 {
            discard;
        }
        out = vec4<f32>(cs, a);
    } else {
        if a <= 1.0 {
            discard;
        }
        let full = cs * a;
        if pass_.x == 1u {
            out = vec4<f32>(min(full, vec3<f32>(1.0)), a - 1.0);
        } else {
            out = vec4<f32>(max(full - vec3<f32>(1.0), vec3<f32>(0.0)), 0.0);
        }
    }
#ifndef SRGB_OUTPUT
    out = vec4<f32>(srgb_to_linear(out.rgb), out.a);
#endif
    return out;
}
