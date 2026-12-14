// The paper: after tone mapping. Fibre grain (fine noise), granulation blotches (slow noise), a warm paper tint
// the pigment is glazed on (multiplied, so light colours keep the paper white), and a vignette where the wash dries darker.
import bevy_prism::post::PostInput;
import prism_generated::paper::params;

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
    let px = in.frag_coord.xy;
    let fine = hash(floor(px)) - 0.5;
    let fibre = vnoise(px * vec2<f32>(0.9, 0.35)) - 0.5;        // short horizontal fibres
    let blotch = vnoise(px / 60.0) - 0.5;
    let grain = fine * 0.5 + fibre * 0.8 + blotch * 1.2;
    var c = in.color.rgb;
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    // luminous pixels (beams) take only a little of the paper
    let paper_k = 1.0 - smoothstep(0.85, 1.4, l) * 0.8;
    c = c * (1.0 + grain * params.grain * paper_k);
    c = mix(c, c * params.tint.rgb, params.tint_mix * paper_k);
    // pigment never reaches pure black on paper
    c = max(c, vec3<f32>(params.floor_level));
    let v = (in.uv - 0.5) * 2.0;
    let vig = 1.0 - params.vignette * smoothstep(0.45, 1.5, dot(v, v));
    return vec4<f32>(c * vig, in.color.a);
}
