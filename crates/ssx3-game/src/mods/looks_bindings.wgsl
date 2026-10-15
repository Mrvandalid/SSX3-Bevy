// The presentation mods' bindings in the GS materials (`gs.rs`: terrain,
// its shadows' redraw, models, riders; `looks.rs`): the anisotropic sampler
// and the table's header, which is all zeros with the mods off (then nothing
// here is read but `look_table[0]` and `look_table[3]`).

#define_import_path ssx3::looks_bindings

#import ssx3::looks::{Grad, sharp_grad}

// Linear within and across levels, repeating, 16× anisotropy (`looks.rs`,
// `SHARP_SAMPLER`); binding 15 is its 1 × 1 image, unread.
@group(#{MATERIAL_BIND_GROUP}) @binding(16) var sharp_sampler: sampler;
// `ssx3_mods::sharp_textures::header`: on, anisotropy, bias, the lightmaps'
// filter (0 the GS's bilinear, 1 B-spline, 2 Catmull-Rom); then whether
// `clean-edges` is on, and three words unused.
@group(#{MATERIAL_BIND_GROUP}) @binding(17) var<storage, read> look_table: array<u32>;

// Whether `sharp-textures` is on.
fn sharp_on() -> bool {
    return look_table[0] != 0u;
}

// `sharp_grad` with the mod's anisotropy and bias.
fn sharp(dx: vec2<f32>, dy: vec2<f32>, size: vec2<f32>) -> Grad {
    return sharp_grad(dx, dy, size, bitcast<f32>(look_table[1]), bitcast<f32>(look_table[2]));
}

// The lightmaps' filter (0 the GS's).
fn lightmap_filter() -> u32 {
    return look_table[3];
}

// Whether `clean-edges` is on (word 4; `looks.rs`, `Looks::edges`). The
// shaders ask only when the view has more than one sample (`SAMPLES`).
fn edges_on() -> bool {
    return look_table[4] != 0u;
}
