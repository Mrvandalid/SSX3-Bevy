// The `snow-spray` mod's flakes (`snow_spray.rs`, docs/mods.md): the game's
// spray texture on a sprite facing the screen, stretched along the flake's
// motion over `stretch` seconds, MODULATEd by the particle's colour, shaded
// as a small sphere by its racer's light set (normalised to its mean, so the
// colour's mean stays the game's), faded against the scene's depth behind it,
// and blended as the game's spray, (Cs - Cd) * As + Cd.

struct View {
    clip_from_view: mat4x4<f32>,
    view_from_world: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    // Lighting (0 or 1), soft (0 or 1), the stretch's seconds, unused.
    options: vec4<f32>,
    // Eight light sets of ten coefficients: c0, x², y², z², xy, zx, yz, x,
    // y, z (game axes, Z up).
    sets: array<vec4<f32>, 80>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var spray_texture: texture_2d<f32>;
@group(1) @binding(1) var spray_sampler: sampler;
#ifdef MULTISAMPLED
@group(1) @binding(2) var depth_texture: texture_depth_multisampled_2d;
#else
@group(1) @binding(2) var depth_texture: texture_depth_2d;
#endif

struct Vertex {
    @builtin(vertex_index) index: u32,
    @location(0) centre: vec3<f32>,
    @location(3) rgba: vec4<f32>,
    @location(4) half: f32,
    // The bound on half the side (NDC).
    @location(5) cap: f32,
    @location(6) velocity: vec3<f32>,
    @location(7) light: f32,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) rgba: vec4<f32>,
    // Where on the flake's sphere (the view's x and y, unit at its rim).
    @location(2) sphere: vec2<f32>,
    // The flake's distance from the eye and half its side (metres).
    @location(3) depth: vec2<f32>,
    @location(4) @interpolate(flat) light: i32,
}

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    // The six corners (two triangles), (0, 0) of the texture at the corner
    // left and up.
    var corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, -1.0));
    let corner = corners[v.index];
    let uv = vec2<f32>(corner.x * 0.5 + 0.5, 0.5 - corner.y * 0.5);
    let c = view.view_from_world * vec4<f32>(v.centre, 1.0);
    let w = max(-c.z, 1.0e-3);
    // Half the side, held to the bound as the game's sprites are (on y).
    let scale_y = view.clip_from_view[1][1];
    let half = min(v.half, v.cap * w / max(abs(scale_y), 1.0e-6));
    // The travel over the stretch, on the plane at the flake's depth.
    let m = view.view_from_world * vec4<f32>(v.centre + v.velocity * view.options.z, 1.0);
    var d = vec2<f32>(0.0);
    if (m.z < -1.0e-3) {
        d = m.xy * (c.z / m.z) - c.xy;
    }
    let len = length(d);
    var dir = vec2<f32>(1.0, 0.0);
    if (len > 1.0e-5) {
        dir = d / len;
    }
    let perp = vec2<f32>(-dir.y, dir.x);
    // The corner in the stretch's frame: x along the travel.
    let along = dot(corner, dir);
    let across = dot(corner, perp);
    let at = c.xy + d * 0.5 + dir * along * (half + len * 0.5) + perp * across * half;
    out.position = view.clip_from_view * vec4<f32>(at, c.z, 1.0);
    out.uv = uv;
    out.rgba = v.rgba;
    out.sphere = corner;
    out.depth = vec2<f32>(w, half);
    out.light = i32(v.light);
    return out;
}

// The distance from the eye of a depth-buffer value (the projection's
// z row: clip z = a z + b, clip w = c z).
fn distance_of(ndc: f32) -> f32 {
    let a = view.clip_from_view[2][2];
    let b = view.clip_from_view[3][2];
    let c = view.clip_from_view[2][3];
    let den = ndc * c - a;
    if (ndc <= 0.0 || abs(den) < 1.0e-9) {
        return 1.0e9;
    }
    return -b / den;
}

fn shade(light: i32, n: vec3<f32>) -> vec3<f32> {
    var t = array<f32, 10>(1.0, n.x * n.x, n.y * n.y, n.z * n.z, n.x * n.y, n.z * n.x, n.y * n.z, n.x, n.y, n.z);
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 10; k += 1) {
        sum += view.sets[light * 10 + k].rgb * t[k];
    }
    // Seven tenths of the shading: a flake is lit through, not a solid ball.
    return clamp(mix(vec3<f32>(1.0), sum, 0.7), vec3<f32>(0.55), vec3<f32>(1.6));
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let scene = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);
    if (in.position.z <= scene) {
        discard;
    }
    let t = textureSample(spray_texture, spray_sampler, in.uv);
    // The texel MODULATEd by the colour (128: 1.0), the alpha's 128 for 1.
    var rgb = t.rgb * in.rgba.rgb / 128.0;
    var a = t.a * 255.0 * in.rgba.a / (128.0 * 128.0);
    if (view.options.x > 0.5 && in.light >= 0) {
        // The sphere's normal facing the eye, into the world's (game) axes.
        let r2 = dot(in.sphere, in.sphere);
        let nv = vec3<f32>(in.sphere, sqrt(max(1.0 - r2, 0.0)));
        let nb = normalize((view.world_from_view * vec4<f32>(nv, 0.0)).xyz);
        rgb *= shade(in.light, vec3<f32>(nb.x, -nb.z, nb.y));
    }
    if (view.options.y > 0.5) {
        // Fade over twice the flake's half side (5 cm to 1 m) of clearance.
        let gap = distance_of(scene) - in.depth.x;
        a *= clamp(gap / clamp(in.depth.y * 2.0, 0.05, 1.0), 0.0, 1.0);
    }
    return vec4<f32>(min(rgb, vec3<f32>(1.0)), a);
}
