// Painterly filter, one pass on the HDR image before Bevy's effect stack (so bloom runs on the painted image):
//  1. the sample point is displaced by low-frequency noise (the hand-painted wobble of every edge),
//  2. a 4-sector Kuwahara filter (mean of the quadrant with the least variance: flat washes, hard painted edges),
//  3. colour bleed: the chroma of a ring of wider samples replaces part of the chroma of the result,
//  4. luminous bypass: pixels brighter than `bypass` (beams, crystals, sparks: they are HDR) stay as they were.
import bevy_prism::post::{PostInput, load_source};
import prism_generated::painterly::params;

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

// mean (rgb) and variance (w) of the quadrant [x0..x1] x [y0..y1] around `c`
fn quadrant(c: vec2<i32>, x0: i32, x1: i32, y0: i32, y1: i32) -> vec4<f32> {
    var sum = vec3<f32>(0.0);
    var sq = 0.0;
    var n = 0.0;
    for (var y = y0; y <= y1; y++) {
        for (var x = x0; x <= x1; x++) {
            // clamp the HDR so that one bright texel does not own the variance
            let s = min(load_source(c + vec2<i32>(x, y)).rgb, vec3<f32>(2.0));
            sum += s;
            let l = lum(s);
            sq += l * l;
            n += 1.0;
        }
    }
    let m = sum / n;
    let lm = lum(m);
    return vec4<f32>(m, max(sq / n - lm * lm, 0.0));
}

fn post(in: PostInput) -> vec4<f32> {
    let src = in.color;
    let wob = (vec2<f32>(vnoise(in.frag_coord.xy / 70.0), vnoise(in.frag_coord.xy / 70.0 + 31.7)) - 0.5) * params.wobble;
    let c = vec2<i32>(in.frag_coord.xy + wob);
    let r = i32(params.radius);
    let q0 = quadrant(c, -r, 0, -r, 0);
    let q1 = quadrant(c, 0, r, -r, 0);
    let q2 = quadrant(c, -r, 0, 0, r);
    let q3 = quadrant(c, 0, r, 0, r);
    var best = q0;
    if q1.w < best.w { best = q1; }
    if q2.w < best.w { best = q2; }
    if q3.w < best.w { best = q3; }
    var col = best.rgb;
    // colour bleed: chroma from a ring of wider samples
    var ring = vec3<f32>(0.0);
    let rr = params.bleed;
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 0.785398 + hash(in.frag_coord.xy * 0.01) * 0.5;
        ring += min(load_source(c + vec2<i32>(i32(cos(a) * rr), i32(sin(a) * rr))).rgb, vec3<f32>(2.0));
    }
    ring /= 8.0;
    let chroma = ring - vec3<f32>(lum(ring));
    col = vec3<f32>(lum(col)) + mix(col - vec3<f32>(lum(col)), chroma, params.bleed_mix);
    // luminous bypass
    let k = smoothstep(params.bypass, params.bypass * 1.6, lum(src.rgb));
    return vec4<f32>(mix(col, src.rgb, k), src.a);
}
