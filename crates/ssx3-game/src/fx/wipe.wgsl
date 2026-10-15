// The iris wipe (`wipe_iris_draw` 0x2EBD88, `wipe.rs`): the side quads and
// the two strips over 40 columns, filled where they cover, on the 640 x 480
// screen stretched over the node.
#import bevy_ui::ui_vertex_output::UiVertexOutput

struct IrisParams {
    colour: vec4<f32>,
    sides: vec4<f32>,
    columns: array<vec4<f32>, 40>,
}

@group(1) @binding(0)
var<uniform> params: IrisParams;

fn covered(p: vec2<f32>) -> bool {
    // The quads left of cx - r and right of cx + r.
    if p.x < params.sides.x || p.x >= params.sides.y {
        return true;
    }
    // The strips: between columns k and k + 1 (x falling), the top one from
    // 0 down to the line between their tops, the bottom one from the line
    // between their bottoms down to 480.
    for (var k = 0u; k < 39u; k++) {
        let a = params.columns[k];
        let b = params.columns[k + 1u];
        if p.x <= a.x && p.x >= b.x && a.x > b.x {
            let s = (a.x - p.x) / (a.x - b.x);
            return p.y < mix(a.y, b.y, s) || p.y >= mix(a.z, b.z, s);
        }
    }
    return false;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    if !covered(in.uv * vec2<f32>(640.0, 480.0)) {
        discard;
    }
    return params.colour;
}
