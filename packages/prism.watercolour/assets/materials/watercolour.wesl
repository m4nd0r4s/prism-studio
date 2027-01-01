// A painterly surface: pigment density noise (a few octaves of value noise over the world position, so a
// wall keeps one wash across its meshes), granulation (fine noise), and edge pooling: pigment gathers and
// darkens at the border of every face (the uv of a primitive's face runs 0..1) and where the surface turns
// away from the eye. Lit (Bevy PBR), fully rough: light and shadow stay real, the paint is only the albedo.
import bevy_prism::surface::{SurfaceInput, Surface, default_surface};
import prism_generated::watercolour;

fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.3183099 + vec3<f32>(0.1, 0.2, 0.3));
    q *= 17.0;
    return fract(q.x * q.y * q.z * (q.x + q.y + q.z));
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(i + vec3(0.0, 0.0, 0.0)), hash(i + vec3(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash(i + vec3(0.0, 1.0, 0.0)), hash(i + vec3(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash(i + vec3(0.0, 0.0, 1.0)), hash(i + vec3(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash(i + vec3(0.0, 1.0, 1.0)), hash(i + vec3(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    return 0.55 * vnoise(p) + 0.3 * vnoise(p * 2.1 + 5.0) + 0.15 * vnoise(p * 4.3 + 11.0);
}

fn surface(in: SurfaceInput) -> Surface {
    var s = default_surface();
    let wp = in.world_position;
    let n = normalize(in.world_normal);
    let v = normalize(in.view_dir);
    // pigment density: a slow wash plus a second, finer one that stretches along the wash
    let wash = fbm(wp * watercolour::params.scale);
    let density = mix(1.0 + watercolour::params.variation, 1.0 - watercolour::params.variation, wash);
    // granulation: pigment settling in the paper's valleys
    let grain = vnoise(wp * watercolour::params.scale * 24.0) - 0.5;
    var c = watercolour::params.color.rgb * density * (1.0 + grain * watercolour::params.granulation);
    // edge pooling at the border of the face (primitives have uv 0..1 per face)
    let e = min(min(in.uv.x, in.uv.y), min(1.0 - in.uv.x, 1.0 - in.uv.y));
    let pool = 1.0 - watercolour::params.edge * (1.0 - smoothstep(0.0, watercolour::params.edge_width, e));
    // and where the surface turns away
    let rim = 1.0 - watercolour::params.edge * 0.6 * pow(1.0 - clamp(abs(dot(n, v)), 0.0, 1.0), 3.0);
    c = c * pool * rim;
    // watercolour is a transparent glaze: shift darker pigment towards the cold side
    c = mix(c, c * vec3<f32>(0.88, 0.92, 1.05), clamp(1.0 - density, 0.0, 1.0));
    s.base_color = c;
    s.roughness = 1.0;
    s.metallic = 0.0;
    s.reflectance = 0.04;
    return s;
}
