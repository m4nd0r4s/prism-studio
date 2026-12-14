// Painted edge darkening from depth and normal discontinuities: not a black line but pigment pooling at the border,
// a cool dark colour, wobbled by noise so that it is not a uniform stroke. Skips luminous pixels.
import bevy_prism::post::PostInput;
import bevy_prism::scene;
import prism_generated::edges::params;

fn lum(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.299, 0.587, 0.114)); }

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

fn post(in: PostInput) -> vec4<f32> {
    let f = in.frag_coord;
    let d = scene::depth_linear(f);
    let n = scene::normal(f);
    let wob = 0.6 + 0.8 * vnoise(f.xy / 23.0);
    let t = params.thickness * wob;
    var edge = 0.0;
    let offsets = array<vec2<f32>, 8>(
        vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0),
        vec2(0.7, 0.7), vec2(-0.7, 0.7), vec2(0.7, -0.7), vec2(-0.7, -0.7));
    for (var i = 0; i < 8; i++) {
        let p = vec4<f32>(clamp(f.xy + offsets[i] * t, vec2(0.5), in.size - 0.5), f.zw);
        edge = max(edge, smoothstep(0.0, params.depth_threshold, abs(scene::depth_linear(p) - d) / max(d, 0.001) - params.depth_threshold * 0.5));
        edge = max(edge, smoothstep(0.0, 0.5, params.normal_threshold - dot(scene::normal(p), n)));
    }
    let lit = 1.0 - smoothstep(params.bypass, params.bypass * 1.6, lum(in.color.rgb));
    let ink = params.color.rgb;
    return vec4<f32>(mix(in.color.rgb, in.color.rgb * ink, edge * params.strength * lit), in.color.a);
}
