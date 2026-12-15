// Prism material pack: a procedural grain from the world position (value noise, four octaves), mixed
// between two colours: stone, sandstone, concrete, wood. `stretch` pulls the grain along y (wood),
// `scale` is grains per world unit, `contrast` sharpens the mix. The pattern is in world space,
// so neighbouring meshes line up and scaling a mesh does not stretch it.
import bevy_prism::surface::{SurfaceInput, Surface, default_surface};
import prism_generated::pack_stone::params;

fn hash31(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.3183099 + vec3<f32>(0.71, 0.113, 0.419));
    q = q * 17.0;
    return fract(q.x * q.y * q.z * (q.x + q.y + q.z));
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash31(i), hash31(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash31(i + vec3<f32>(0.0, 1.0, 0.0)), hash31(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash31(i + vec3<f32>(0.0, 0.0, 1.0)), hash31(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash31(i + vec3<f32>(0.0, 1.0, 1.0)), hash31(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var o = 0; o < 4; o = o + 1) {
        sum = sum + amp * vnoise(q);
        q = q * 2.03 + vec3<f32>(11.7, 3.1, 7.3);
        amp = amp * 0.5;
    }
    return sum;
}

fn surface(in: SurfaceInput) -> Surface {
    var s = default_surface();
    let q = in.world_position * params.scale * vec3<f32>(1.0, params.stretch, 1.0);
    let n = fbm(q);
    let t = clamp((n - 0.45) * params.contrast + 0.5, 0.0, 1.0);
    s.base_color = mix(params.color_a.rgb, params.color_b.rgb, t);
    s.roughness = clamp(params.roughness + (t - 0.5) * 0.2, 0.05, 1.0);
    s.metallic = params.metallic;
    s.reflectance = 0.3;
    return s;
}
