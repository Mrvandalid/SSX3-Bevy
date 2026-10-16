// The `reflections` mod's side in the GS materials' environment passes
// (`reflections.rs`; docs/mods.md): the map's texel replaced by the scene
// seen along the reflected ray, marched through the main view's last
// captured picture (colour, and the view depth in metres in alpha). With
// the mod off the table is zeros and `reflected` returns the map's texel
// as it was: nothing else is read.

#define_import_path ssx3::reflections

#import bevy_pbr::mesh_view_bindings::view

struct Reflect {
    // x: 1 on; y: steps along a ray; z: the ray's reach (m); w: strength.
    a: vec4<f32>,
    // x: the game's map's share kept; y, z: the capture's size (texels).
    b: vec4<f32>,
    // The main view's viewport (x, y, width, height; pixels): another view
    // (the split screen's second) keeps the game's map.
    viewport: vec4<f32>,
    // The capture's clip space from the world (its frame's camera).
    clip_from_world: mat4x4<f32>,
}

// The capture (`reflections.rs`, `SCENE`): RGB the picture's values, A the
// view depth in metres (65000 where nothing was drawn: the sky).
@group(#{MATERIAL_BIND_GROUP}) @binding(19) var reflect_scene: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(20) var reflect_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(21) var<storage, read> reflect_params: Reflect;

const SKY_DEPTH: f32 = 60000.0;

// The capture's coordinates and depth (the clip's w) of a world point, or
// w <= 0 behind the capture's camera.
fn project(p: vec3<f32>) -> vec3<f32> {
    let c = reflect_params.clip_from_world * vec4<f32>(p, 1.0);
    if c.w <= 0.0001 {
        return vec3<f32>(-1.0, -1.0, 0.0);
    }
    let ndc = c.xy / c.w;
    return vec3<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, c.w);
}

fn on_screen(uv: vec2<f32>) -> bool {
    return all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
}

fn depth_at(uv: vec2<f32>) -> f32 {
    let size = reflect_params.b.yz;
    let t = vec2<i32>(clamp(floor(uv * size), vec2<f32>(0.0), size - 1.0));
    return textureLoad(reflect_scene, t, 0).a;
}

// Fades a hit near the capture's edges, where the picture runs out.
fn edge_fade(uv: vec2<f32>) -> f32 {
    let e = min(uv, 1.0 - uv);
    return clamp(min(e.x, e.y) * 12.0, 0.0, 1.0);
}

// The map's mean colour (0-255), from 4 x 4 taps over it at its second
// level: the reflection's strength and tint, so a map's light stays its own.
fn map_mean(map: texture_2d<f32>, s: sampler) -> vec3<f32> {
    let level = min(1.0, f32(textureNumLevels(map) - 1u));
    var sum = vec3<f32>(0.0);
    for (var j = 0u; j < 4u; j++) {
        for (var i = 0u; i < 4u; i++) {
            sum += textureSampleLevel(map, s, (vec2<f32>(f32(i), f32(j)) + 0.5) / 4.0, level).rgb;
        }
    }
    return sum / 16.0 * 255.0;
}

// The environment pass's texel (0-255, `game` the map's) for a pixel at
// `world` (m) with the normal `n` (world axes), `pixel` its place on the
// target; `map`, `s` the material's map for its mean.
fn reflected(game: vec4<f32>, world: vec3<f32>, n_in: vec3<f32>, pixel: vec2<f32>, map: texture_2d<f32>, s: sampler) -> vec4<f32> {
    if reflect_params.a.x == 0.0 || dot(n_in, n_in) < 1e-6 || any(abs(view.viewport - reflect_params.viewport) > vec4<f32>(0.5)) {
        return game;
    }
    let n = normalize(n_in);
    let v = normalize(world - view.world_position);
    // The surface seen from behind (a two-sided mesh's back): the normal
    // turned to the eye.
    let nf = select(n, -n, dot(n, v) > 0.0);
    let r = reflect(v, nf);
    let steps = u32(reflect_params.a.y);
    let reach = reflect_params.a.z;
    // Each pixel's steps offset a little (interleaved gradient noise), so
    // the steps' bands blur into a fine grain.
    let jitter = fract(52.982918 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
    let origin = world + nf * 0.05;
    var hit = false;
    var uv = vec2<f32>(0.0);
    var last = 0.0;
    for (var k = 0u; k < steps; k++) {
        // Steps growing with the distance (quadratic), finer near the surface.
        let f = (f32(k) + jitter) / f32(steps);
        let t = reach * f * f + 0.1;
        let q = project(origin + r * t);
        if q.z <= 0.0 || !on_screen(q.xy) {
            break;
        }
        let d = depth_at(q.xy);
        // Behind what the capture shows, by less than the step's own
        // length (or a little thicker, for what lies close): a hit.
        let thick = max(0.6, (t - last) * 2.0 + t * 0.03);
        if q.z > d + 0.05 && q.z < d + thick && d < SKY_DEPTH {
            // Refined between the last step and this one.
            var lo = last;
            var hi = t;
            for (var i = 0u; i < 4u; i++) {
                let mid = 0.5 * (lo + hi);
                let m = project(origin + r * mid);
                if m.z > depth_at(m.xy) + 0.05 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            uv = project(origin + r * hi).xy;
            hit = true;
            break;
        }
        last = t;
    }
    var colour = game.rgb;
    var weight = 0.0;
    if hit {
        colour = textureSampleLevel(reflect_scene, reflect_sampler, uv, 0.0).rgb * 255.0;
        weight = edge_fade(uv);
    } else {
        // Nothing hit: the sky, if the ray's direction at infinity is on the
        // capture where nothing was drawn.
        let c = reflect_params.clip_from_world * vec4<f32>(r, 0.0);
        if c.w > 0.0001 {
            let sky = vec2<f32>(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5);
            if on_screen(sky) && depth_at(sky) >= SKY_DEPTH {
                colour = textureSampleLevel(reflect_scene, reflect_sampler, sky, 0.0).rgb * 255.0;
                weight = edge_fade(sky);
            }
        }
    }
    let scene = min(colour * map_mean(map, s) / 255.0 * reflect_params.a.w, vec3<f32>(255.0));
    let rgb = mix(game.rgb, scene, weight * (1.0 - reflect_params.b.x));
    return vec4<f32>(round(rgb), game.a);
}
