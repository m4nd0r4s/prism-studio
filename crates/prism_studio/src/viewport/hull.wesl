// The selection outline: the selected mesh drawn again with its front faces culled and every
// vertex pushed a few pixels out along its normal on the screen, so only a rim around the
// silhouette shows. The colour is the `MeshTag`: 1 is the primary selection, anything else a
// secondary one.
import bevy_pbr::render::{
    forward_io::{Vertex, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

const OUTLINE_PX: f32 = 2.4;

struct HullOut {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) tag: u32,
};

@vertex
fn vertex(vertex_in: Vertex) -> HullOut {
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(v.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    var clip = position_world_to_clip(world.xyz);
    @if(VERTEX_NORMALS) {
        let n = mesh_functions::mesh_normal_local_to_world(v.normal, v.instance_index);
        let cn = (view.clip_from_world * vec4<f32>(n, 0.0)).xy;
        if length(cn) > 1e-6 {
            let dir = normalize(cn);
            clip = vec4<f32>(clip.xy + dir * OUTLINE_PX * 2.0 / view.viewport.zw * clip.w, clip.zw);
        }
    }
    var out: HullOut;
    out.position = clip;
    out.tag = mesh_functions::get_tag(v.instance_index);
    return out;
}

@fragment
fn fragment(in: HullOut) -> @location(0) vec4<f32> {
    if in.tag == 1u {
        return vec4<f32>(1.0, 0.62, 0.12, 1.0);
    }
    return vec4<f32>(0.9, 0.42, 0.08, 1.0);
}
