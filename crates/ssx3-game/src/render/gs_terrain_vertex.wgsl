// A terrain patch's vertices (`gs.rs`, `TerrainMaterial` and
// `TerrainShadowMaterial`): Bevy's own mesh vertex shader's position, normal
// and coordinates, and whether the vertex lies past the far plane, for the
// kind-1 and -2 programs' clip test (docs/code/render.md, "The clip test"):
// a triangle with a vertex past the far plane isn't drawn. With
// `TERRAIN_PATCH` (the terrain's own meshes), a patch the frame's lists
// leave out (`tess.rs`: past its list's limit, or behind an occluder) has
// every vertex put at one point, so none of its triangles is drawn. With
// `PATCH_INDEX` (the terrain's meshes, and the shadow overlays' with the
// `soft-seams` mod on) the patch's index goes on to the fragment shader.

#import bevy_pbr::{mesh_functions, view_transformations::position_world_to_clip}

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
#ifdef VERTEX_NORMALS
    @location(1) normal: vec3<f32>,
#endif
#ifdef VERTEX_UVS_A
    @location(2) uv: vec2<f32>,
#endif
#ifdef VERTEX_UVS_B
    @location(3) uv_b: vec2<f32>,
#endif
#ifdef PATCH_INDEX
    @location(8) patch_index: u32,
#endif
}

#ifdef TERRAIN_PATCH
// A bit per patch, set for those not drawn this frame (`TerrainMaterial`).
@group(#{MATERIAL_BIND_GROUP}) @binding(7) var<storage, read> hidden: array<u32>;
#endif

// As the fragment shaders (`gs_terrain.wgsl`, `gs_terrain_shadow.wgsl`)
// declare it.
struct TerrainVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    // 1 at a vertex past the far plane, 0 before it: above 0 all over a
    // triangle with such a vertex (taken inside the pixel's coverage).
    @location(4) @interpolate(perspective, centroid) past_far: f32,
    // The world position again, interpolated across the screen without
    // perspective: routine 364 makes the shadow's (S, T) per vertex with Q 1,
    // which the GS interpolates affinely (`gs_terrain_shadow.wgsl`).
    @location(5) @interpolate(linear) world_affine: vec4<f32>,
#ifdef PATCH_INDEX
    // The vertex's patch, for the `soft-seams` mod (`soft_seams.wgsl`).
    @location(6) @interpolate(flat) patch_id: u32,
#endif
}

@vertex
fn vertex(vertex: Vertex) -> TerrainVertexOutput {
    var out: TerrainVertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_affine = out.world_position;
    // Past the far plane: the clip's depth below 0 (Bevy's depth is
    // reversed, 0 at the far plane; `projection.rs`).
    out.past_far = select(0.0, 1.0, out.position.z < 0.0);
#ifdef TERRAIN_PATCH
    if ((hidden[vertex.patch_index >> 5u] >> (vertex.patch_index & 31u)) & 1u) != 0u {
        out.position = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
#endif
#ifdef PATCH_INDEX
    out.patch_id = vertex.patch_index;
#endif
#ifdef VERTEX_NORMALS
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex.instance_index);
#endif
#ifdef VERTEX_UVS_A
    out.uv = vertex.uv;
#endif
#ifdef VERTEX_UVS_B
    out.uv_b = vertex.uv_b;
#endif
    return out;
}
