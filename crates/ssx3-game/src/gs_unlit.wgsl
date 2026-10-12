// A script sprite (`gs.rs`, `UnlitMaterial`): the particle clouds, halos and
// the crowds' flashes as the GS draws them. The texture's raw bytes
// MODULATEd by the vertex colour (1.0 being 0x80): (T * C) >> 7 per
// channel, alpha too, at most 255; then the blend: 0 and 2 give Cs * As >> 7
// to add to the frame or take off it (ALPHA modes 7 and 9), 1 blends by
// As / 0x80 (mode 5), premultiplied: past 1 the blend carries past the
// source, Cs over Cd x (2 - As) here and Cs x (As - 1) added by the carry's
// draw (CARRY, `UnlitMaterial::carry`).

#import bevy_pbr::forward_io::VertexOutput

struct UnlitParams {
    // x: the blend (0 added, 1 blended, 2 taken off).
    blend: vec4<u32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> params: UnlitParams;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = round(textureSample(base_texture, base_sampler, in.uv) * 255.0);
    var c = vec4<f32>(128.0);
#ifdef VERTEX_COLORS
    // The vertex colour's bytes, truncated and held to 0-255.
    c = floor(clamp(in.color * 128.0, vec4<f32>(0.0), vec4<f32>(255.0)));
#endif
    let m = min(floor(t * c / 128.0), vec4<f32>(255.0));
    if params.blend.x == 1u {
        let f = m.a / 128.0;
#ifdef CARRY
        if (f <= 1.0) {
            discard;
        }
        return vec4<f32>(m.rgb / 255.0 * (f - 1.0), 0.0);
#else
        if (f > 1.0) {
            return vec4<f32>(m.rgb / 255.0, f - 1.0);
        }
        return vec4<f32>(m.rgb / 255.0 * f, f);
#endif
    }
    return vec4<f32>(min(floor(m.rgb * m.a / 128.0), vec3<f32>(255.0)) / 255.0, 0.0);
}
