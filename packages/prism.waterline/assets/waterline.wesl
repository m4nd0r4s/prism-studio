// The whole picture of prism.waterline, one art pixel at a time. Everything is mixed in display values (the
// palettes are picked by eye) and turned to light at the end.
//
// back, front: r = light from the left, g = material * 12, b = light from the right, a = there is something.
// canvas: the colours a script drew; alpha 255 a body, 1..200 a line (how strong), 201..254 a shadow in the water.
// palette: 0-2 sky, 3-4 cloud, 5 sun, 6 line, 7 mist, 8-10 deep water, 11 ink of the sprites, 12 tint of the water, 13.. material * 3.
import bevy_prism::surface2d::{Surface2dInput, Surface2d, default_surface2d};
import prism_generated::waterline;

const W: f32 = 480.0;
const H: f32 = 270.0;

fn pal(i: i32) -> vec3<f32> { return textureLoad(waterline::palette, vec2<i32>(i, 0), 0).rgb; }
// the masks can be wider than the picture; these take columns of the place
fn back_at(p: vec2<f32>) -> vec4<f32> { return textureLoad(waterline::back, vec2<i32>(clamp(p, vec2(0.0), vec2<f32>(textureDimensions(waterline::back)) - 1.0)), 0); }
fn far_at(p: vec2<f32>) -> vec4<f32> { return textureLoad(waterline::far, vec2<i32>(clamp(p, vec2(0.0), vec2<f32>(textureDimensions(waterline::far)) - 1.0)), 0); }
fn front_at(p: vec2<f32>) -> vec4<f32> { return textureLoad(waterline::front, vec2<i32>(clamp(p, vec2(0.0), vec2<f32>(textureDimensions(waterline::front)) - 1.0)), 0); }
fn drawn_at(p: vec2<f32>) -> vec4<f32> { return textureLoad(waterline::canvas, vec2<i32>(clamp(p, vec2(0.0), vec2(W - 1.0, H - 1.0))), 0); }

fn h1(n: f32) -> f32 { return fract(sin(n * 127.1 + 3.7) * 43758.547); }
fn h2(q: vec2<f32>) -> f32 {
    var p = fract(q * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}
fn sn(x: f32) -> f32 {
    let i = floor(x);
    var f = x - i;
    f = f * f * (3.0 - 2.0 * f);
    return mix(h1(i), h1(i + 1.0), f);
}
fn ns(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(h2(i), h2(i + vec2(1.0, 0.0)), f.x), mix(h2(i + vec2(0.0, 1.0)), h2(i + vec2(1.0, 1.0)), f.x), f.y);
}
fn fb(p: vec2<f32>) -> f32 { return ns(p) * 0.5 + ns(p * 2.03 + 5.0) * 0.27 + ns(p * 4.1 + 9.0) * 0.15 + ns(p * 8.3 + 2.0) * 0.08; }
// bands with an uneven hand
fn bd(x: f32, n: f32, p: vec2<f32>) -> f32 { return floor(x * n + (ns(p * vec2(0.16, 0.9)) - 0.5) * 0.75 + 0.5) / n; }

fn ramp(m: f32, light: f32) -> vec3<f32> {
    let i = 13 + (i32(m) - 1) * 3;
    let s = floor(clamp(light, 0.0, 1.0) * 7.0 + 0.5) / 7.0;
    if s < 0.5 { return mix(pal(i), pal(i + 1), s * 2.0); }
    return mix(pal(i + 1), pal(i + 2), s * 2.0 - 1.0);
}

fn sky(p: vec2<f32>, yh: f32, t: f32) -> vec3<f32> {
    let sun = waterline::params.sun;
    let moon = waterline::params.moon;
    let day = sun.z;
    let night = sun.w;
    let g = bd(clamp(p.y / yh, 0.0, 1.0), 16.0, p);
    var c = mix(pal(0), pal(1), g * 2.0);
    if g >= 0.5 { c = mix(pal(1), pal(2), g * 2.0 - 1.0); }
    let sd = length(p - sun.xy);
    c = mix(c, pal(5), day * bd(exp(-sd / 70.0), 9.0, p * 1.3) * 0.42);
    if night > 0.02 {
        let cell = floor(p / 5.0);
        let k = h2(cell);
        let q = p - cell * 5.0 - 2.0;
        if k > 0.968 && p.y < yh - 30.0 {
            let b = h1(k * 91.0);
            let tw = 0.55 + 0.45 * sin(t * 0.8 + k * 800.0);
            let cross = b > 0.90 && (q.x == 0.0 || q.y == 0.0) && tw > 0.5;
            if (q.x == 0.0 && q.y == 0.0) || cross { c = mix(c, vec3(0.90, 0.94, 1.0), night * (0.3 + 0.7 * b) * tw * (1.0 - p.y / (yh - 20.0))); }
        }
        let md = length(p - moon.xy);
        if md < 24.0 { c = mix(c, pal(4), 0.13 * night); }
        if md < 17.0 { c = mix(c, pal(4), 0.20 * night); }
        if md < 8.6 && length(p - moon.xy - vec2(4.5, -2.5)) > 7.6 { c = mix(c, vec3(0.97, 0.97, 0.93), night); }
    }
    if sd < 13.5 { c = mix(c, mix(pal(5), vec3(1.0, 0.985, 0.93), 0.62), day * (1.0 - moon.w * 0.85)); }
    let cover = moon.w * 0.16;
    for (var i = 0; i < 2; i++) {
        let f = f32(i);
        let u = vec2((p.x + waterline::params.view.x * 0.03) * (0.0085 + 0.005 * f) - t * (0.0022 + 0.0016 * f) + f * 13.0 + 2.3, p.y * (0.034 + 0.022 * f) + f * 5.0);
        let n = fb(u);
        let cv = 0.545 - cover + 0.035 * f + 0.10 * smoothstep(70.0, 125.0, p.y) - 0.05 * smoothstep(40.0, 0.0, p.y);
        if n > cv {
            let b = fb(u + vec2(0.02, 0.085 + 0.03 * f));
            var l = clamp((n - b) * 6.5 + 0.45 - cover * 1.6, 0.0, 1.0);
            l = floor(l * 3.0 + 0.5) / 3.0;
            let den = select(0.55, 1.0, n > cv + 0.03);
            c = mix(c, mix(pal(3), pal(4), l), den * select(0.5, 0.86, i == 0) * mix(1.0, 0.55, night));
        }
    }
    return c;
}

// the share of the light that comes from the right
fn side() -> f32 {
    if waterline::params.sun.w > 0.5 { return 0.75; }
    return clamp((waterline::params.sun.x - 130.0) / 170.0, 0.0, 1.0);
}

fn land(p: vec2<f32>, yh: f32, t: f32) -> vec3<f32> {
    let sun = waterline::params.sun;
    var c = sky(p, yh, t);
    let mid = waterline::params.view.y;
    var b = back_at(p + vec2(mid, 0.0));
    var m = floor(b.g * 255.0 / 12.0 + 0.5);
    if b.a < 0.5 || m > 9.5 {
        b = far_at(p + vec2(waterline::params.view.z, 0.0));
        m = floor(b.g * 255.0 / 12.0 + 0.5);
    }
    if b.a > 0.5 && m > 0.5 && m < 9.5 {
        if m > 8.5 {
            c = mix(ramp(5.0, 0.25), vec3(1.0, 0.79, 0.42), smoothstep(0.25, 0.8, sun.w + (1.0 - sun.z) * 0.4));
        } else {
            c = ramp(m, mix(b.r, b.b, side()));
            let sd = length((p - sun.xy) * vec2(1.0, 1.3));
            if m < 4.5 { c = mix(c, pal(5), sun.z * bd(exp(-sd / 60.0), 7.0, p) * 0.34); }
        }
    }
    let y = p.y - yh;
    let a1 = (y + 19.0 - 5.0 * sn((p.x + mid) * 0.011 + t * 0.02)) / 13.0;
    let a2 = (y + 4.0) / 6.0;
    let q1 = fb(vec2((p.x + mid) * 0.011 - t * 0.011, p.y * 0.055 + t * 0.004));
    let q2 = fb(vec2((p.x + mid) * 0.02 + t * 0.018, p.y * 0.11));
    var ms = exp(-a1 * a1) * smoothstep(0.34, 0.66, q1) * 0.95 + exp(-a2 * a2) * smoothstep(0.35, 0.7, q2) * 0.8;
    ms = bd(ms * waterline::params.moon.z, 7.0, p * 0.8);
    // rain hides what is far
    ms = max(ms, waterline::params.moon.w * 0.34 * smoothstep(-90.0, 0.0, y));
    return mix(c, pal(7), clamp(ms, 0.0, 0.93));
}

fn ripple(i: i32) -> vec4<f32> {
    switch i {
        case 0: { return waterline::params.ripple0; }
        case 1: { return waterline::params.ripple1; }
        case 2: { return waterline::params.ripple2; }
        case 3: { return waterline::params.ripple3; }
        case 4: { return waterline::params.ripple4; }
        default: { return waterline::params.ripple5; }
    }
}
fn glow(i: i32) -> vec4<f32> {
    switch i {
        case 0: { return waterline::params.glow0; }
        case 1: { return waterline::params.glow1; }
        case 2: { return waterline::params.glow2; }
        default: { return waterline::params.glow3; }
    }
}

// the same numbers as `surface_at` of the crate
fn surface_y(x: f32, yc: f32, t: f32) -> f32 {
    let wx = x + waterline::params.view.x;
    var y = 0.8 * sin(wx * 0.045 + t * 0.8) + 0.5 * sin(wx * 0.11 - t * 1.1);
    for (var i = 0; i < 6; i++) {
        let r = ripple(i);
        if r.w > 0.0 {
            let d = abs(x - r.x) - r.z * 30.0;
            y += r.w * exp(-r.z * 1.5) * sin(d * 0.5) * exp(-d * d / 100.0) * 3.0;
        }
    }
    return yc + floor(0.5 + y);
}

fn surface2d(in: Surface2dInput) -> Surface2d {
    var out = default_surface2d();
    let p = floor(clamp(in.uv, vec2(0.0), vec2(0.99999)) * vec2(W, H));
    let sun = waterline::params.sun;
    let moon = waterline::params.moon;
    let day = sun.z;
    let night = sun.w;
    let yh = waterline::params.water.x;
    let yc = waterline::params.water.y;
    let keel = waterline::params.water.z;
    let t = waterline::params.water.w;
    let wind = waterline::params.air.x;
    let flow = waterline::params.air.y;
    let rain = moon.w;
    let view = waterline::params.view.x;
    let ys = surface_y(p.x, yc, t);
    let under = p.y > ys;
    var c = vec3(0.0);
    if p.y < yh {
        c = land(p, yh, t);
    } else if !under {
        let d = (p.y - yh) / (yc - yh);
        let rough = 1.0 + rain * 0.8 + abs(flow) * 0.5;
        let rp = (sin(p.y * (1.5 - d * 0.7) + t * 1.1 + 2.0 * sn(p.x * 0.02 + t * 0.1)) * (0.5 + d * 1.6) + sin(p.y * 0.55 - t * 0.7) * d * 1.4) * rough;
        // the water goes by faster the nearer it is
        let wx = p.x + floor(view * mix(0.55, 1.0, d));
        let seg = ns(vec2(wx * 0.03 + t * 0.05, p.y * 0.5));
        let r = vec2(clamp(p.x + floor(rp * (0.4 + seg) + 0.5), 0.0, W - 1.0), 2.0 * yh - 1.0 - p.y - floor((p.y - yh) * 0.72));
        c = land(r, yh, t);
        c = mix(c, pal(12), 0.16 + 0.30 * d * d + rain * 0.18);
        c = mix(c, c * c * 1.15, 0.18);
        let st = ns(vec2(wx * 0.018 + t * (0.03 - flow * 0.10), p.y * 0.62 - t * 0.10));
        if st > 0.73 { c = mix(c, pal(2), 0.20 * (1.0 - night * 0.4)); }
        if st < 0.22 { c *= 0.93; }
        // the sprites in the mirror
        if p.y >= keel {
            let rs = drawn_at(vec2(p.x + floor(rp * 0.8 + 0.5), 2.0 * keel - p.y - 1.0));
            if rs.a > 0.99 { c = mix(c, rs.rgb * pal(11) * 0.72, 0.66); }
        }
        // glints
        let run = t * (1.2 + h1(p.y * 3.0) * 1.5) * (1.0 + abs(flow) * 7.0) * select(1.0, -1.0, flow > 0.0);
        let u = wx + h1(p.y) * 97.0 + run + 4096.0;
        let sl = floor(u / 13.0);
        let id = h2(vec2(sl, p.y));
        let len = 3.0 + floor(h1(id * 77.0) * 9.0);
        let near = exp(-abs(p.x - sun.x) / (16.0 + d * 46.0)) * day + exp(-abs(p.x - moon.x) / (8.0 + d * 26.0)) * night;
        if id > 0.965 - near * 0.50 * (1.0 - rain * 0.6) - abs(flow) * 0.10 && u - sl * 13.0 < len * (0.55 + 0.5 * d) && sin(t * 0.9 + id * 900.0) > -0.35 {
            c = mix(c, mix(pal(6), pal(5), 0.35 * day), 0.55 + 0.4 * near);
        }
        // rings
        for (var i = 0; i < 6; i++) {
            let w = ripple(i);
            if w.w > 0.0 {
                let e = length((p - vec2(w.x, min(w.y, yc - 2.0))) * vec2(1.0, 3.4));
                if abs(e - w.z * 17.0) < 0.9 && h2(p + floor(w.z * 8.0)) > w.z * 0.42 { c = mix(c, pal(6), clamp(w.w, 0.0, 1.0) * clamp(1.1 - w.z * 0.45, 0.0, 0.8)); }
            }
        }
        // rain on the water
        if rain > 0.02 {
            let cell = vec2(floor(p.x / 9.0), floor(p.y / 4.0));
            let beat = floor(t * 5.0 + h2(cell) * 5.0);
            let k = h2(cell + beat * 1.7);
            let at = vec2(floor(h1(k * 31.0) * 6.0), floor(h1(k * 57.0) * 4.0));
            let q = p - cell * vec2(9.0, 4.0) - at;
            if k < rain * 0.34 && q.y == 0.0 && q.x >= 0.0 && q.x < 3.0 { c = mix(c, pal(6), 0.5); }
        }
        if p.y < yh + 1.0 { c = mix(c, pal(7), 0.35); }
    } else {
        let d = (p.y - yc) / (H - yc);
        let a = p.x + view + (p.y - yc) * (0.55 - (sun.x - 240.0) * 0.004);
        let b1 = step(0.5, ns(vec2(a * 0.0105 + 1.7 + sin(t * 0.05) * 0.2, 1.0)));
        let b2 = step(0.60, ns(vec2(a * 0.019 + 7.0 - t * 0.01, 4.0)));
        c = mix(pal(9), pal(8), (b1 * 0.75 + b2 * 0.35) * (1.0 - rain * 0.5));
        // what stands under the water: 10 far bed, 11 near bed, 12 wood and stone, 13 weeds
        let b = back_at(vec2(p.x + view, p.y));
        let m = floor(b.g * 255.0 / 12.0 + 0.5);
        if b.a > 0.5 && m > 9.5 {
            let s = floor(mix(b.r, b.b, side()) * 5.0 + 0.5) / 5.0;
            if m < 10.5 { c = mix(pal(9), pal(10), 0.34 - s * 0.14); }
            else if m < 11.5 { c = mix(pal(9), pal(10), 0.74 - s * 0.26); }
            else if m < 12.5 { c = mix(pal(10) * 0.72, pal(8), s * 0.62); }
            else { c = mix(pal(10) * 0.9, mix(pal(8), pal(25), 0.35), s * 0.75); }
        }
        c = mix(c, pal(10), d * 0.25);
        let pt = p + vec2(view + t * (1.2 - flow * 22.0) + 4096.0, -sin(t * 0.2) * 5.0);
        let pc = floor(pt / 9.0);
        if h2(pc) > 0.975 {
            let q = floor(pt - pc * 9.0);
            if q.x == 4.0 && q.y == 4.0 { c = mix(c, pal(6), 0.22); }
        }
    }
    // lights: warm in the air, pale in the water
    for (var i = 0; i < 4; i++) {
        let g = glow(i);
        if g.w > 0.0 {
            let e = exp(-length((p - g.xy) * select(vec2(1.0, 1.0), vec2(1.0, 2.2), !under && p.y > yh)) / max(g.z, 1.0));
            if under { c = mix(c, mix(pal(6), vec3(1.0, 0.86, 0.55), 0.35), bd(e, 5.0, p) * 0.55 * g.w); }
            else { c = mix(c, vec3(1.0, 0.76, 0.42), bd(e, 6.0, p) * 0.42 * g.w * (0.25 + 0.75 * night)); }
        }
    }
    let s = drawn_at(p);
    let kind = floor(s.a * 255.0 + 0.5);
    if kind > 254.0 {
        if under {
            c = mix(c, s.rgb * mix(pal(8) * 1.7 + 0.12, vec3(1.0), 0.18 + 0.30 * sun.w), 0.86 - 0.22 * (p.y - yc) / (H - yc));
        } else {
            let lit = sun.x * day + moon.x * night > p.x;
            let e = drawn_at(p + vec2(select(-1.0, 1.0, lit), 0.0)).a;
            let top = drawn_at(p - vec2(0.0, 1.0)).a;
            let rim = mix(pal(5), pal(4), night);
            c = s.rgb * pal(11);
            if top < 0.99 { c = mix(c, rim, 0.26); }
            if e < 0.99 { c = mix(c, rim, 0.34); }
        }
    } else if kind > 200.0 {
        c = mix(c, s.rgb * pal(10) * 1.1, (kind - 200.0) / 54.0);
    } else if kind > 0.0 {
        let k = kind / 200.0;
        // a line keeps its own colour as far as it has one
        let grey = max(s.r, max(s.g, s.b)) - min(s.r, min(s.g, s.b));
        let own = mix(select(mix(pal(6), pal(7), 0.3), mix(pal(6), vec3(1.0), 0.3), under), s.rgb, clamp(grey * 3.0, 0.0, 1.0));
        c = mix(c, own, k);
    }
    if !under && p.y > ys - 1.0 {
        if h2(vec2(floor((p.x + view + t * 3.0) / 17.0), floor(t * 0.25))) > 0.07 { c = mix(pal(6), vec3(1.0), 0.25); }
    }
    if p.y == ys - 1.0 && h2(vec2(floor((p.x + view) / 9.0), floor(t * 0.6))) > 0.72 { c = mix(c, pal(6), 0.55); }
    // what is near the eye
    let sway = floor(0.5 + sin(t * 0.75 + p.y * 0.03 + (p.x + view) * 0.012) * clamp((yc + 4.0 - p.y) / 70.0, 0.0, 1.0) * 1.25 * wind);
    let f = front_at(vec2(p.x + view + sway, p.y));
    if f.a > 0.5 {
        c = ramp(floor(f.g * 255.0 / 12.0 + 0.5), mix(f.r, f.b, side()));
        if p.y > ys { c = mix(c, pal(10) * 0.55, 0.9); }
    }
    if !under {
        for (var i = 0; i < 10; i++) {
            let g = f32(i);
            let v = floor(vec2(fract(h1(g * 3.0) - view * 0.0018) * 480.0 + sin(t * 0.25 + g) * 16.0, yh + 9.0 + h1(g * 7.0) * 40.0 + cos(t * 0.33 + g * 2.0) * 7.0));
            if p.x == v.x && p.y == v.y { c = mix(c, vec3(1.0, 0.93, 0.55), night * (1.0 - rain) * smoothstep(0.35, 0.95, sin(t * 0.9 + g * 2.1))); }
        }
        if rain > 0.02 {
            let lane = floor((p.x + p.y * 0.25) / 2.0);
            let fall = p.y - t * (210.0 + 60.0 * h1(lane)) + h1(lane * 7.0) * 300.0;
            let drop = floor(fall / 46.0);
            if h2(vec2(lane, drop)) < rain * 0.16 && fall - drop * 46.0 < 7.0 { c = mix(c, pal(6), 0.26); }
        }
    }
    // a rainy day is a grey one
    if rain > 0.0 { c = mix(c, (vec3(dot(c, vec3(0.3, 0.55, 0.15))) * 0.72 + pal(1) * 0.10) * vec3(0.94, 1.0, 1.06), rain * 0.55); }
    let fade = waterline::params.air.z;
    if fade > 0.0 { c = mix(c, pal(10) * 0.28, clamp(floor((fade * 1.25 + (ns(p * vec2(0.05, 0.3)) - 0.5) * 0.25 * (1.0 - fade)) * 12.0) / 12.0, 0.0, 1.0)); }
    let lo = c / 12.92;
    let hi = pow((max(c, vec3(0.0)) + 0.055) / 1.055, vec3(2.4));
    out.color = select(hi, lo, c <= vec3(0.04045));
    return out;
}
