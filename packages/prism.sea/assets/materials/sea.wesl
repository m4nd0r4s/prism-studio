// The sea of prism.sea. `waves()` is the twin of `waves()` in crate/src/waves.rs: change both.
// vertex(): five swells with narrow crests, running with the wind, that flatten towards the edge of the
// fine grid so that the far sea joins without a seam. surface(): foam on crests, along the shore (from
// the prepass depth) and in the wake; dark water, a glow in thin crests, a cheap sky reflection.
// The camera needs `DepthPrepass` and `Msaa::Off` for the shore.
import bevy_prism::surface::{SurfaceInput, Surface, VertexInput, VertexOut, default_surface, default_vertex, NORMAL_SPACE_WORLD};
import bevy_prism::scene::{scene_depth_linear, fragment_depth_linear};
import bevy_prism::noise::{simplex2, fbm2};
import prism_generated::sea_material;

struct Varyings {
    height01: f32,
    steep: f32,
}

fn swell(p: vec2<f32>, t: f32, wdir: vec2<f32>, turn: f32, len: f32, amp: f32) -> vec3<f32> {
    let cs = cos(turn);
    let sn = sin(turn);
    let dir = vec2<f32>(cs * wdir.x - sn * wdir.y, sn * wdir.x + cs * wdir.y);
    let k = 6.2831853 / len;
    let phase = k * dot(dir, p) - sqrt(9.81 * k) * t;
    let s = 0.5 + 0.5 * sin(phase);
    let slope = amp * 2.0 * s * cos(phase) * k;
    return vec3<f32>(amp * (2.0 * s * s - 0.75), slope * dir.x, slope * dir.y);
}

// (height, d/dx, d/dz) at 1 m of `wave_height`.
fn waves(p: vec2<f32>, t: f32, d: vec2<f32>) -> vec3<f32> {
    let sets = 0.8 + 0.3 * sin(p.x * 0.031 + t * 0.11) * sin(p.y * 0.027 - t * 0.09);
    return (swell(p, t, d, 0.0, 31.0, 0.45)
        + swell(p, t, d, 0.28, 19.0, 0.27)
        + swell(p, t, d, -0.4, 11.0, 0.16)
        + swell(p, t, d, 0.7, 6.5, 0.085)
        + swell(p, t, d, -0.95, 3.8, 0.035)) * sets;
}

fn vertex(in: VertexInput, v: ptr<function, Varyings>) -> VertexOut {
    var out = default_vertex(in);
    let P = sea_material::params;
    let q = out.world_position.xz - P.grid.xy;
    let near = 1.0 - smoothstep(0.6, 0.97, max(abs(q.x), abs(q.y)) / P.grid.z);
    let w = waves(out.world_position.xz, in.time, P.wind.xy) * P.wind.z * near;
    out.world_position.y += w.x;
    out.world_normal = normalize(vec3<f32>(-w.y, 1.0, -w.z));
    (*v).height01 = w.x / max(P.wind.z, 1e-3);
    (*v).steep = length(w.yz);
    return out;
}

// How much foam the wake of the boat at `boat.xy`, going `boat.zw`, leaves at `p`.
fn wake(p: vec2<f32>, torn: f32) -> f32 {
    let P = sea_material::params;
    if P.wake.x < 0.01 {
        return 0.0;
    }
    let rel = p - P.boat.xy;
    let back = -dot(rel, P.boat.zw) - P.wake.y * 0.35;
    let side = abs(rel.x * P.boat.w - rel.y * P.boat.z) + (torn - 0.5) * (0.5 + 0.05 * max(-dot(rel, P.boat.zw), 0.0));
    if back < -P.wake.y * 0.5 || back > 60.0 {
        return 0.0;
    }
    let age = max(back, 0.0) / (14.0 + 34.0 * P.wake.x);
    let arm = P.wake.y * 0.16 + max(back + P.wake.y * 0.6, 0.0) * 0.30;
    let v = 1.0 - smoothstep(0.0, 0.45 + 0.05 * max(back, 0.0), abs(side - arm));
    let churn = (1.0 - smoothstep(0.2, 1.0 + 0.05 * max(back, 0.0), side)) * step(0.0, back);
    return saturate(max(v * 0.8, churn) * exp(-age * 2.6) * P.wake.x * (0.15 + 1.5 * torn));
}

fn surface(in: SurfaceInput, v: Varyings) -> Surface {
    var s = default_surface();
    let P = sea_material::params;
    let t = in.time;
    let p = in.world_position.xz;
    let depth = max(scene_depth_linear(in.frag_coord) - fragment_depth_linear(in.frag_coord), 0.0);
    let view = normalize(in.view_dir);
    let dist = length(in.view_dir);

    let adv = P.wind.xy * t * 0.9;
    let e = 0.08;
    let q = p * 0.55 - adv;
    let r0 = fbm2(q, 2, 2.0, 0.5);
    let rx = fbm2(q + vec2<f32>(e, 0.0), 2, 2.0, 0.5);
    let rz = fbm2(q + vec2<f32>(0.0, e), 2, 2.0, 0.5);
    let slope = vec2<f32>(rx - r0, rz - r0) / e * 0.11 * P.foam_amount.y;
    let n = normalize(in.world_normal + vec3<f32>(-slope.x, 0.0, -slope.y));

    let torn = simplex2(p * 1.5 + vec2<f32>(t * 0.35, -t * 0.2)) * 0.5 + 0.5;
    let fine = smoothstep(0.35, 0.65, simplex2(p * 0.9 + vec2<f32>(0.0, t * 0.3)) * 0.35 + torn * 0.5 + 0.25);
    let crest = smoothstep(0.62, 1.0, v.height01 * 0.9 + 0.55 * v.steep + 0.35 * (torn - 0.5)) * P.foam_amount.x;
    // The shore breathes: two lines of foam that come and go.
    let run = 0.5 + 0.5 * sin(t * 0.7 + p.x * 0.05 + p.y * 0.04);
    let shore = (1.0 - smoothstep(0.35, 1.1 + 1.6 * torn * run, depth)) * (0.5 + 0.5 * fine);
    let foam = smoothstep(0.12, 0.55, max(max(crest * fine, shore * P.foam_amount.z), wake(p, torn)));

    let facing = saturate(dot(n, view));
    let thin = smoothstep(-0.3, 0.9, v.height01);
    let shoal = 1.0 - smoothstep(0.0, 6.0, depth);
    let c = mix(P.deep.rgb, P.shallow.rgb, saturate(thin * 0.55 + shoal * 0.8));
    let refl = reflect(-view, n);
    let sky = mix(P.horizon.rgb, P.zenith.rgb, pow(saturate(refl.y), 0.5));
    let fresnel = 0.02 + 0.98 * pow(1.0 - facing, 5.0);

    s.base_color = mix(c, P.foam.rgb, foam);
    s.roughness = mix(0.28, 0.8, foam);
    s.metallic = 0.0;
    s.reflectance = 0.5;
    s.emissive = sky * P.foam_amount.w * min(fresnel, 0.6) * (1.0 - foam);
    s.normal = normalize(mix(n, in.world_normal, foam * 0.8));
    s.normal_space = NORMAL_SPACE_WORLD;
    return s;
}
