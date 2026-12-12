// The ID pass of the viewport: every pick proxy draws its `MeshTag` as a colour, so one shared
// material serves every entity. The tag is split over red, green and blue (24 bits); the target is
// read back as 8-bit values, so the camera is HDR (a half float holds `n / 255` exactly enough to
// round back to `n`) and nothing tone maps or dithers it.
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_functions::get_tag;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let tag = get_tag(in.instance_index);
    return vec4<f32>(
        f32(tag & 255u) / 255.0,
        f32((tag >> 8u) & 255u) / 255.0,
        f32((tag >> 16u) & 255u) / 255.0,
        1.0,
    );
}
