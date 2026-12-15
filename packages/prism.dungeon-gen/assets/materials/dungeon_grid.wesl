// A prototype grid: a checker and thin lines computed from the world position, on the two axes that
// lie in the plane of the face (the dominant axis of the normal is dropped), so floors, walls and
// ceilings all get a grid whose cells are `cell` world units. Lit (Bevy PBR), rough.
import bevy_prism::surface::{SurfaceInput, Surface, default_surface};
import prism_generated::dungeon_grid::params;

fn plane_coords(wp: vec3<f32>, n: vec3<f32>) -> vec2<f32> {
    let a = abs(n);
    if (a.y >= a.x && a.y >= a.z) {
        return wp.xz;
    }
    if (a.x >= a.z) {
        return wp.zy;
    }
    return wp.xy;
}

fn surface(in: SurfaceInput) -> Surface {
    var s = default_surface();
    let n = normalize(in.world_normal);
    let q = plane_coords(in.world_position, n) / params.cell;
    // the checker: alternate cells
    let parity = abs(fract((floor(q.x) + floor(q.y)) * 0.5)) * 2.0;
    var c = mix(params.color_a.rgb, params.color_b.rgb, parity * params.checker);
    // the lines: close to a whole number on either axis
    let f = abs(fract(q + 0.5) - 0.5);
    let edge = min(f.x, f.y);
    let half_width = params.line_width * 0.5;
    let line = 1.0 - smoothstep(half_width, half_width + 0.015, edge);
    c = mix(c, params.line_color.rgb, line);
    s.base_color = c;
    s.roughness = 0.85;
    s.metallic = 0.0;
    s.reflectance = 0.04;
    return s;
}
