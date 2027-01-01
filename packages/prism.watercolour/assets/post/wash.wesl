// The picture painted again: watercolour on paper by day, charcoal by night, oil where a lamp falls.
//
// Everything that looks like paint (the wobble of an edge, stains, strokes) is noise on the *world*, in
// two octaves picked by the distance, so that it stays on the things while the camera moves and keeps
// its size on the screen. Only the grain is on the screen, as the paper is. What has no depth is the
// sky, which this shader paints itself. A water that is not in the prepass is found with a plane.
import bevy_prism::post::{PostInput, sample_source};
import bevy_prism::scene;
import prism_generated::wash_post::params;

fn hash3(c: vec3<i32>) -> f32 {
    var h = ((u32(c.x) * 0x8da6b343u) ^ (u32(c.y) * 0xd8163841u)) ^ (u32(c.z) * 0xcb1ab31fu);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777215.0;
}

fn vn3(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(hash3(i), hash3(i + vec3(1, 0, 0)), u.x), mix(hash3(i + vec3(0, 1, 0)), hash3(i + vec3(1, 1, 0)), u.x), u.y);
    let b = mix(mix(hash3(i + vec3(0, 0, 1)), hash3(i + vec3(1, 0, 1)), u.x), mix(hash3(i + vec3(0, 1, 1)), hash3(i + vec3(1, 1, 1)), u.x), u.y);
    return mix(a, b, u.z);
}

fn vn2(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash3(vec3(i, 7)), hash3(vec3(i + vec2(1, 0), 7)), u.x), mix(hash3(vec3(i + vec2(0, 1), 7)), hash3(vec3(i + vec2(1, 1), 7)), u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    return (vn2(p) * 0.5 + vn2(p * 2.03 + 3.1) * 0.27 + vn2(p * 4.1 + 7.7) * 0.15 + vn2(p * 8.3 + 1.3) * 0.08);
}

fn lum(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.299, 0.587, 0.114)); }

const SKY: f32 = 0.0;
const SEA: f32 = 1.0;
const SOLID: f32 = 2.0;

struct Hit {
    kind: f32,
    dist: f32,
    p: vec3<f32>,
    dir: vec3<f32>,
    n: vec3<f32>,
}

fn hit(f: vec2<f32>) -> Hit {
    var h = place(f);
    if h.kind == SOLID {
        h.n = scene::normal(vec4<f32>(f, 0.0, 1.0));
    }
    return h;
}

// The same without which way a solid thing faces.
fn place(f: vec2<f32>) -> Hit {
    var h: Hit;
    let frag = vec4<f32>(f, 0.0, 1.0);
    let eye = scene::camera_position();
    let w = scene::world_position(frag);
    let away = length(w - eye);
    h.dir = (w - eye) / away;
    if away < 1.0e7 && w.y > params.water {
        h.kind = SOLID;
        h.p = w;
        h.dist = away;
        return h;
    }
    h.n = vec3<f32>(0.0, 1.0, 0.0);
    if h.dir.y < -0.0004 && eye.y > params.water {
        h.kind = SEA;
        h.dist = (params.water - eye.y) / h.dir.y;
        h.p = eye + h.dir * h.dist;
        return h;
    }
    h.kind = SKY;
    h.dist = 1.0e5;
    h.p = h.dir * 1.0e3;
    return h;
}

// Where the paint of a point sits: on the world, or on the body that carries it (`WashAnchor`).
struct Paint {
    p: vec3<f32>,
    // of the smaller size: the noise is multiplied by 2 to this
    level: f32,
    // how much of the next size is in it
    blend: f32,
}

fn paint_space(h: Hit) -> Paint {
    var o: Paint;
    if h.kind == SKY {
        o.p = h.dir * vec3<f32>(1.0, 1.6, 1.0) + vec3<f32>(5.0);
        o.level = 0.678;
        o.blend = 0.0;
        return o;
    }
    var q = h.p;
    if h.kind == SOLID && distance(h.p, params.anchor.xyz) < params.anchor.w {
        let v = h.p - params.anchor.xyz;
        let r = params.anchor_turn;
        let u = -r.xyz;
        q = v + 2.0 * cross(u, cross(u, v) + r.w * v);
    }
    // the far water is seen edge on: paint it in broad flat strokes on the screen's own angles
    if h.kind == SEA && h.dir.y > -0.07 {
        o.p = vec3<f32>(atan2(h.dir.x, h.dir.z) * 2.0, h.dir.y * 22.0, 3.0);
        o.level = 0.678;
        o.blend = 0.0;
        return o;
    }
    let s = log2(max(h.dist, 0.5));
    o.p = q;
    o.level = -floor(s);
    o.blend = fract(s);
    return o;
}

// Three octaves at the size the distance asks for, mixed with three at twice that size. Two of them are the same noise (each octave has its
// own place by its absolute size), so four are enough, and nothing jumps when the size changes.
fn paint_noise(o: Paint, freq: f32, shift: f32) -> f32 {
    let p = o.p * freq;
    let l = o.level;
    let b = o.blend;
    var v = octave(p, l, shift) * (0.5 - 0.25 * b) + octave(p, l + 1.0, shift) * (0.25 - 0.125 * b);
    if b < 0.97 {
        v += octave(p, l + 2.0, shift) * 0.125 * (1.0 - b);
    } else {
        v += 0.0625 * (1.0 - b);
    }
    if b > 0.01 {
        v += octave(p, l - 1.0, shift) * 0.5 * b;
    } else {
        v += 0.25 * b;
    }
    return v / 0.875;
}

fn octave(p: vec3<f32>, level: f32, shift: f32) -> f32 {
    return vn3(p * exp2(level) + shift + level * 3.37);
}

// ---- the sky, which the scene does not have ----
fn clouds(dir: vec3<f32>, t: f32) -> f32 {
    let c = dir.xz / (max(dir.y, 0.0) + 0.16);
    let warp = vn2(c * 0.9 + 4.0) - 0.5;
    return fbm2(c * vec2<f32>(0.85, 1.15) + warp * 1.2 + vec2<f32>(t * 0.006, 0.0));
}

fn sky_day(dir: vec3<f32>, t: f32) -> vec3<f32> {
    let up = saturate(dir.y);
    var c = mix(params.horizon.rgb, params.zenith.rgb, smoothstep(0.0, 0.55, up + 0.10 * (vn3(dir * 6.0) - 0.5)));
    // dusk comes up from the horizon
    let dusk = 4.0 * params.night * (1.0 - params.night);
    c = mix(c, vec3<f32>(0.93, 0.50, 0.24), dusk * 0.85 * (1.0 - smoothstep(0.0, 0.35, up)));
    c = mix(c, vec3<f32>(0.42, 0.30, 0.42), dusk * 0.6 * smoothstep(0.15, 0.6, up));
    let k = clouds(dir, t);
    let body = smoothstep(0.62 - 0.34 * params.clouds, 0.72 - 0.30 * params.clouds, k);
    let under = smoothstep(0.02, 0.10, k - clouds(dir + vec3<f32>(0.0, 0.05, 0.0), t) + 0.05);
    let white = mix(vec3<f32>(1.0), vec3<f32>(0.62, 0.66, 0.74), under * 0.55 * body);
    c = mix(c, white, body * 0.85);
    let sun = dot(dir, params.sun.xyz);
    return mix(c, vec3<f32>(1.0, 0.98, 0.9), smoothstep(0.9985, 0.9990, sun) + 0.35 * smoothstep(0.95, 1.0, sun));
}

// What the distance fades into: the air at the horizon, a little bluer than the sky there.
fn air_day() -> vec3<f32> {
    let dusk = 4.0 * params.night * (1.0 - params.night);
    return mix(mix(params.horizon.rgb, params.zenith.rgb, 0.38), vec3<f32>(0.80, 0.52, 0.42), dusk * 0.8);
}

fn sky_night(dir: vec3<f32>, t: f32) -> f32 {
    let up = saturate(dir.y);
    let k = clouds(dir, t * 1.5);
    var v = mix(0.30, 0.05, smoothstep(-0.02, 0.5, up)) * (0.35 + 1.3 * k);
    let moon = dot(dir, params.sun.xyz);
    v += 0.38 * smoothstep(0.90, 1.0, moon) * (0.5 + k) + smoothstep(0.9988, 0.9992, moon);
    return v;
}

// ---- a beam of light: what of it a ray crosses, and how much of it falls on a point ----
// how bright the beam is at `p` (0 at its rim), and how far along it `p` is
fn beam_at(p: vec3<f32>) -> vec2<f32> {
    let v = p - params.beam.xyz;
    let along = dot(v, params.beam_to.xyz);
    if along < 0.0 || along > params.beam.w {
        return vec2<f32>(0.0, along);
    }
    let r = length(v - along * params.beam_to.xyz) / (params.beam_more.x + along * tan(params.beam_to.w));
    return vec2<f32>(saturate(1.0 - r * r), along);
}

struct Air {
    glow: f32,
    p: vec3<f32>,
}

fn beam_air(eye: vec3<f32>, dir: vec3<f32>, far: f32) -> Air {
    var o: Air;
    o.p = eye;
    // the cone, with its tip behind the lamp
    let slope = tan(params.beam_to.w);
    let axis = params.beam_to.xyz;
    let v = eye - (params.beam.xyz - axis * params.beam_more.x / slope);
    let c2 = 1.0 / (1.0 + slope * slope);
    let dd = dot(dir, axis);
    let vd = dot(v, axis);
    let a = dd * dd - c2;
    let b = dd * vd - c2 * dot(dir, v);
    let c = vd * vd - c2 * dot(v, v);
    let disc = b * b - a * c;
    var t0 = 0.0;
    var t1 = far;
    if disc > 0.0 && abs(a) > 1e-6 {
        let s = sqrt(disc);
        let lo = min((-b - s) / a, (-b + s) / a);
        let hi = max((-b - s) / a, (-b + s) / a);
        if a < 0.0 {
            t0 = max(t0, lo);
            t1 = min(t1, hi);
        } else if dd > 0.0 {
            t0 = max(t0, hi);
        } else {
            t1 = min(t1, lo);
        }
    } else if a < 0.0 {
        return o;
    }
    // between the lamp and the end
    let start = dot(eye - params.beam.xyz, axis);
    if abs(dd) > 1e-4 {
        let ta = -start / dd;
        let tb = (params.beam.w - start) / dd;
        t0 = max(t0, min(ta, tb));
        t1 = min(t1, max(ta, tb));
    } else if start < 0.0 || start > params.beam.w {
        return o;
    }
    if t1 <= t0 {
        return o;
    }
    var sum = 0.0;
    var where_ = 0.0;
    for (var i = 0; i < 6; i++) {
        let t = mix(t0, t1, (f32(i) + 0.5) / 6.0);
        let g = beam_at(eye + dir * t);
        // as much light in every slice of the beam: it thins out as it opens, and is lost towards its end
        let d = g.x / (params.beam_more.x + g.y * slope) * exp(-g.y * 0.030) * smoothstep(1.0, 0.9, g.y / params.beam.w);
        sum += d;
        where_ += d * t;
    }
    o.glow = 1.0 - exp(-sum / 6.0 * (t1 - t0) * 0.75);
    o.p = eye + dir * (where_ / max(sum, 1e-5));
    return o;
}

fn post(in: PostInput) -> vec4<f32> {
    if params.strength <= 0.0 {
        return in.color;
    }
    let px = in.frag_coord.xy;
    let k = in.size.y / 720.0;
    let h0 = hit(px);
    let o0 = paint_space(h0);

    // 1. The hand is not steady: everything below looks at a point a little to the side.
    let jump = floor(in.time * params.boil) * 13.7;
    let wob = vec2<f32>(paint_noise(o0, 5.5, 0.0 + jump), paint_noise(o0, 5.5, 31.0 + jump)) - 0.5;
    let fine_wob = vec2<f32>(vn2(px / k * 0.09 + 3.0), vn2(px / k * 0.09 + 57.0)) - 0.5;
    let q = clamp(px + (wob * 11.0 + fine_wob * 2.0) * params.wobble * k, vec2<f32>(0.5), in.size - 0.5);
    let h = hit(q);
    let o = paint_space(h);

    // 2. The colour, bled a little into its neighbours.
    var c = vec3<f32>(0.0);
    for (var i = 0; i < 9; i++) {
        let a = f32(i) * 2.39996;
        let z = q + 3.6 * params.bleed * k * sqrt(f32(i) / 9.0) * vec2<f32>(cos(a), sin(a));
        c += min(sample_source(z / in.size).rgb, vec3<f32>(4.0));
    }
    c /= 9.0;

    // 3. Lines: where the thing changes (kind, distance, facing), and where a wash of tone ends.
    let tone_noise = paint_noise(o, 7.0, 60.0) - 0.5;
    let level = floor(pow(lum(c), 0.4545) * 6.0 + 1.1 * tone_noise + 0.5);
    var line = 0.0;
    var rim = 0.0;
    var pool = 0.0;
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 0.785398;
        let e = vec2<f32>(cos(a), sin(a));
        let u = hit(clamp(q + e * 1.5 * k, vec2<f32>(0.5), in.size - 0.5));
        let far = place(clamp(q + e * 5.5 * k, vec2<f32>(0.5), in.size - 0.5));
        let tol = 0.06 + 0.25 * (1.0 - abs(dot(h.n, h.dir)));
        let both = step(1.5, h.kind);
        line += max(step(0.5, abs(u.kind - h.kind)), both * max(step(tol, abs(u.dist - h.dist) / h.dist), step(dot(u.n, h.n), 0.72)));
        rim += max(step(0.5, abs(far.kind - h.kind)), both * step(tol * 2.0, abs(far.dist - h.dist) / h.dist));
        let v = sample_source(clamp((q + e * 2.6 * k) / in.size, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        pool += step(0.5, abs(floor(pow(lum(v), 0.4545) * 6.0 + 1.1 * tone_noise + 0.5) - level));
    }
    line = saturate(line / 4.0);
    rim = saturate(rim / 5.0);
    pool = saturate(pool / 5.0);

    let g1 = vn2(mat2x2<f32>(0.87, 0.50, -0.50, 0.87) * px / k * 0.71);
    let g2 = vn2(mat2x2<f32>(0.45, 0.89, -0.89, 0.45) * px / k * 0.33 + 9.0);
    let grain = g1 * 0.55 + g2 * 0.45;
    let sky = h.kind == SKY;
    let paper = params.paper.rgb * (0.965 + 0.05 * grain);
    let hazed = select(1.0 - exp(-h.dist * params.haze), 0.0, sky);

    // ---- the day: washes on paper ----
    var day = vec3<f32>(0.0);
    if params.night < 0.999 {
        var w = c;
        if sky {
            w = pow(sky_day(h.dir, in.time), vec3<f32>(2.2));
        } else {
            let far = pow(air_day(), vec3<f32>(2.2));
            w = mix(w, far, hazed);
        }
        let l = pow(max(lum(w), 1e-4), 0.4545);
        let steps = (floor(l * 6.0 + 1.1 * tone_noise + 0.5)) / 6.0;
        let lq = max(mix(l, steps, select(params.steps, 0.0, sky)), 0.06);
        var v = pow(max(w, vec3<f32>(0.0)), vec3<f32>(0.4545)) * (lq / l);
        v = max(mix(vec3<f32>(lum(v)), v, params.colour), vec3<f32>(0.02));
        // light washes are thin: they go to the white of the paper early
        v = 1.0 - (1.0 - min(v, vec3<f32>(1.0))) * (1.0 - 0.45 * smoothstep(0.35, 0.9, lum(v)));
        // the darkest wash is still transparent: it never gets to black
        v = min(v * 0.93 + 0.07, vec3<f32>(1.0));
        // The density of the pigment: more at a rim, in the grain of the paper and where the water dried last.
        let stain = paint_noise(o, 3.0, 90.0);
        let dried = smoothstep(0.045, 0.0, abs(stain - 0.56)) * step(0.56, stain);
        let bloom = smoothstep(0.56, 0.70, stain);
        var d = 1.0 + params.rims * (0.55 * rim + 0.50 * pool);
        d += params.granulation * (0.50 * (0.5 - grain) + 0.65 * (paint_noise(o, 26.0, 120.0) - 0.5));
        d += params.stains * (0.40 * dried - 0.42 * bloom + 0.7 * (0.5 - stain));
        v = paper * pow(v, vec3<f32>(max(d, 0.25)));
        // Dry brush: the wash stops short of a line and leaves paper.
        let dry = smoothstep(0.56, 0.66, paint_noise(o, 15.0, 150.0)) * rim * (1.0 - line);
        v = mix(v, paper, dry * 0.75 * params.gaps);
        // The pencil under it, broken.
        let pencil = line * smoothstep(0.32, 0.62, paint_noise(o, 20.0, 180.0)) * (1.0 - 0.75 * hazed);
        v = mix(v, vec3<f32>(0.20, 0.18, 0.21), pencil * params.pencil);
        day = v;
    }

    // ---- the night: charcoal, and oil paint where a lamp falls ----
    var night = vec3<f32>(0.0);
    if params.night > 0.001 {
        let l = lum(c);
        var tone = 0.0;
        if sky {
            tone = sky_night(h.dir, in.time);
        } else {
            tone = pow(saturate(l * params.moon_gain), 0.7);
            tone = mix(tone, sky_night(normalize(vec3<f32>(h.dir.x, 0.02, h.dir.z)), in.time) * 0.75, hazed);
        }
        // strokes of the stick follow the form: along the slope on land, flat on water
        let across = select(vec3<f32>(3.0, 14.0, 3.0), vec3<f32>(2.0, 18.0, 2.0), sky);
        var so = o;
        so.p = o.p * across * select(0.22, 0.12, sky);
        let stroke = paint_noise(so, 9.0, 11.0);
        let smudge = paint_noise(o, 3.5, 210.0);
        let hatch = vn2((mat2x2<f32>(0.80, 0.60, -0.60, 0.80) * px) * vec2<f32>(0.035, 0.42) / k);
        if h.kind == SEA {
            // moonlight on the water is a broken path of strokes, never a white slab
            tone = min(tone, 0.40 + 0.75 * smoothstep(0.42, 0.72, stroke));
        }
        let threshold = grain * 0.50 + hatch * 0.18 + stroke * 0.34;
        let ink = smoothstep(threshold - 0.16, threshold + 0.26, 1.0 - saturate(tone * 1.15 + 0.16 * (smudge - 0.5)));
        var v = mix(vec3<f32>(0.74, 0.73, 0.70), vec3<f32>(0.024, 0.024, 0.028) + 0.34 * saturate(tone) * (0.55 + 0.9 * smudge) * (0.8 + 0.4 * g1), ink);
        // chalk on the edges of what stands against the dark
        let chalk = line * step(1.5, h.kind) * smoothstep(0.30, 0.62, g1 * 0.5 + stroke * 0.6) * (1.0 - 0.8 * hazed);
        v = mix(v, vec3<f32>(0.80, 0.79, 0.75), chalk * 0.62 * params.pencil);
        // oil: thick, saturated, laid in strokes
        let lit = smoothstep(params.lamp * 0.5, params.lamp * 1.6, l + params.lamp * 1.1 * (stroke - 0.5) + params.lamp * 0.5 * (grain - 0.5));
        // moonlight glitters on water too, but it is not a lamp: a lamp is warm
        let warm = select(1.0, smoothstep(0.98, 1.25, c.r / max(c.b, 1e-4)), h.kind == SEA);
        var oil = pow(max(c, vec3<f32>(0.0)), vec3<f32>(0.4545));
        let ol = max(lum(oil), 0.01);
        let olq = floor(ol * 7.0 + 1.6 * (stroke - 0.5) + 0.5) / 7.0;
        oil = mix(vec3<f32>(ol), oil, 1.10) * mix(1.0, olq / ol, 0.55) * (0.66 + 0.62 * stroke) * (0.94 + 0.12 * grain);
        oil *= 1.0 - 0.45 * line;
        v = mix(v, oil, saturate(lit) * warm * select(1.0, 0.0, sky && l < params.lamp * 0.5));
        // the search light: a pool of colour laid in strokes, and the beam itself, rubbed out of the charcoal
        if params.beam.w > 0.0 {
            if !sky {
                let g = beam_at(h.p);
                let fade = 1.0 - 0.75 * smoothstep(0.1, 1.0, g.y / params.beam.w);
                let towards = select(saturate(0.25 - 1.6 * dot(h.n, params.beam_to.xyz)), 1.0, h.kind == SEA);
                let edge = smoothstep(0.02, 0.36, g.x + 0.34 * (stroke - 0.5) + 0.12 * (grain - 0.5));
                let sea_gap = select(1.0, smoothstep(0.34, 0.60, stroke * 0.75 + 0.25 * grain + 0.10 * hatch + 0.10 * g.x), h.kind == SEA);
                let pool = saturate(edge * step(0.001, g.x) * fade * towards * params.beam_more.y);
                // on water its own paint; on things their colour, brought out
                let own = pow(max(c, vec3<f32>(0.0)), vec3<f32>(0.4545));
                let thing = mix(params.beam_color.rgb * (0.30 + 0.75 * smudge), own * mix(vec3<f32>(1.0), params.beam_color.rgb, 0.35) * 1.15, 0.72);
                let water = mix(vec3<f32>(0.10, 0.36, 0.36), params.beam_color.rgb, smoothstep(0.35, 0.75, stroke * 0.8 + 0.35 * g.x)) * (0.72 + 0.5 * stroke);
                v = mix(v, select(thing, water, h.kind == SEA) * (1.0 - 0.5 * line), pool * mix(0.30, 1.0, sea_gap));
            }
            let air = beam_air(scene::camera_position(), h.dir, h.dist);
            if air.glow > 0.002 {
                let w = air.p - params.beam.xyz;
                let along = dot(w, params.beam_to.xyz);
                // strokes that run with the beam
                let round = (w - along * params.beam_to.xyz) / (params.beam_more.x + along * tan(params.beam_to.w));
                let streak = vn3(round * 7.0 + vec3<f32>(along * 0.05)) * 0.65 + vn3(round * 17.0 + vec3<f32>(along * 0.12)) * 0.35;
                let gaps = smoothstep(0.30, 0.62, streak * 0.55 + grain * 0.22 + hatch * 0.18 + 0.38 * air.glow - 0.06);
                let rub = saturate(air.glow * (0.55 + 0.9 * streak)) * mix(0.35, 1.0, gaps) * params.beam_color.w;
                v = mix(v, params.beam_color.rgb * (0.80 + 0.35 * streak), rub);
            }
        }
        let edge = length((px / in.size - 0.5) * vec2<f32>(1.0, 1.15));
        v *= 1.0 - 0.55 * smoothstep(0.35, 0.80, edge);
        night = max(v, vec3<f32>(0.0));
    }

    // ---- dusk: the soot comes in from one side and eats the paint ----
    let s = px / in.size.y;
    let creep = fbm2(s * 5.0 + 20.0) * 0.55 + fbm2(s * vec2<f32>(2.0, 9.0)) * 0.25 + grain * 0.12 + 0.55 * (1.0 - px.x / in.size.x) + 0.12 * s.y;
    let front = params.night * 1.75 - 0.10;
    let soot = select(select(smoothstep(creep - 0.05, creep + 0.05, front), 1.0, params.night > 0.999), 0.0, params.night < 0.001);
    var v = mix(day, night, soot);
    // a charred lip where they meet
    v *= 1.0 - 0.6 * smoothstep(0.10, 0.0, abs(front - creep + 0.03)) * step(0.001, params.night) * step(params.night, 0.999);

    // ---- the sheet ----
    let b = min(px, in.size - px) / k;
    // soot that creeps in from its border
    if params.closing > 0.001 {
        let inward = 1.0 - length((px / in.size - 0.5) * vec2<f32>(1.75, 1.85));
        let smoke = fbm2(px / k * 0.011 + vec2<f32>(in.time * 0.05, 0.0)) * 0.62 + fbm2(px / k * 0.05 - vec2<f32>(0.0, in.time * 0.08)) * 0.22 + grain * 0.10 - 0.47;
        let reach = params.closing * 1.25 - 0.62;
        v = mix(vec3<f32>(0.022), v, smoothstep(reach - 0.10, reach + 0.26, inward + smoke * 0.55));
    }
    let torn = min(b.x + 16.0 * (vn2(vec2<f32>(px.y / k * 0.02, 1.0)) - 0.5) + 5.0 * (vn2(vec2<f32>(px.y / k * 0.13, 4.0)) - 0.5),
                   b.y + 16.0 * (vn2(vec2<f32>(px.x / k * 0.02, 8.0)) - 0.5) + 5.0 * (vn2(vec2<f32>(px.x / k * 0.13, 6.0)) - 0.5));
    let sheet = mix(1.0, smoothstep(17.0, 20.0, torn), params.border);
    v *= 1.0 - 0.14 * params.border * smoothstep(27.0, 19.0, torn) * (1.0 - soot);
    v = mix(mix(paper, vec3<f32>(0.03), soot), v, sheet);

    let done = pow(max(v, vec3<f32>(0.0)), vec3<f32>(2.2));
    return vec4<f32>(mix(in.color.rgb, done, params.strength), in.color.a);
}
