// A prismatic shard: unlit, emissive, every facet of the gem its own tone, a rainbow fringe where the
// surface turns away from the camera. Written for flat-shaded gems (one normal per facet).
import bevy_prism::surface::{SurfaceInput, Surface, default_surface};
import prism_generated::shard;

fn spectrum(t: f32) -> vec3<f32> {
    return 0.5 + 0.5 * cos(6.2831853 * (vec3<f32>(0.0, 0.33, 0.67) + t));
}

fn surface(in: SurfaceInput) -> Surface {
    var s = default_surface();
    let n = normalize(in.world_normal);
    let v = normalize(in.view_dir);
    let facet = 0.5 + 0.5 * dot(n.xy, normalize(vec2<f32>(-0.55, 0.85)));
    let edge = pow(1.0 - clamp(abs(dot(n, v)), 0.0, 1.0), 1.5);
    let fringe = spectrum(shard::params.hue + n.x * 0.3 + n.y * 0.2 + in.time * 0.12);
    let shimmer = 0.9 + 0.1 * sin(in.time * 4.0 + shard::params.hue * 20.0 + n.x * 6.0);
    let body = shard::params.color.rgb * (0.1 + 0.9 * facet) * shimmer;
    s.base_color = vec3<f32>(0.0);
    s.emissive = (body + fringe * edge * 0.35) * shard::params.glow;
    s.alpha = 1.0;
    return s;
}
