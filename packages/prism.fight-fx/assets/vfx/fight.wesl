// The particles of a fight. `emit_user` is the kind, in the order of `Burst` in crate/src/lib.rs (`NAMES`); `emit_normal` is where they fly, and its
// length is the amount.
import prism_generated::fight_point::{FightPoint, SpawnInput, UpdateInput, life01};
import bevy_prism::particles::random::random;
import bevy_prism::particles::forces::drag;
import prism_generated::fight_fx::params;

const HIT = 0u;
const SLASH = 1u;
const DUST = 2u;
const SPORES = 3u;
const MOSS = 4u;
const SPARK = 5u;
const BLAZE = 6u;
const ULTIMATE = 7u;
const BONES = 8u;
const CURSE = 9u;
const WARD = 10u;
const PACT = 11u;
const IMPACT = 12u;
const EMBER = 13u;
const MARK = 14u;
const CRIT = 15u;
const PLATE = 16u;
const DRIFT = 17u;
const SHOUT = 18u;
const CAGE = 19u;
const SHARDS = 20u;
const COUNTER = 21u;
const NAME = 22u;
const BRAND = 23u;
const INFLOW = 24u;
const FINGERS = 25u;
const WHISPER = 26u;
const ROTTING = 27u;
const TETHER = 28u;
const SHADE = 29u;
const COINS = 30u;
const RISEUP = 31u;
const CRESCENT = 32u;
const SAND = 33u;
const GUST = 34u;
const IRON = 35u;
const SIPHON = 36u;
const STREAK = 37u;
const BUBBLES = 38u;
const DROPS = 39u;
const STARS = 40u;
const MIRE = 41u;
const WEAK = 42u;
// the kinds that are tinted by the Hour of a seal (the game's magic): a colour in the top twelve bits of `emit_user`, a size in the middle, a shape in two bits
const MOTE = 43u;
const BOLT = 44u;
const RIM = 45u;
const SWIRL = 46u;
const SCATTER = 47u;
const GATHER = 48u;

// the shapes in the atlas (`SHAPES` in crate/src/shapes.rs)
const S_DOT = 0.0;
const S_SHARD = 1.0;
const S_BLADE = 2.0;
const S_BONE = 3.0;
const S_FLAME = 4.0;
const S_COIN = 5.0;
const S_RUNE = 6.0;
const S_SPORES = 7.0;
const S_SPARKLE = 8.0;
const S_CHEVRON = 9.0;
const S_SKULL = 10.0;
const S_WISP = 11.0;
const S_CHUNK = 12.0;
const S_RING = 13.0;
const S_CROSS = 14.0;
const S_DROP = 15.0;

// what each kind is drawn as; `x` and `y` are two random numbers, for the kinds that mix two shapes
fn shape_of(kind: u32, x: f32, y: f32) -> f32 {
    switch kind {
        case HIT: { return select(S_SHARD, S_DROP, y > 0.55); }
        case SLASH: { return S_BLADE; }
        case DUST: { return S_CHUNK; }
        case SPORES: { return S_SPORES; }
        case MOSS: { return S_DROP; }
        case SPARK: { return S_SPARKLE; }
        case BLAZE: { return S_FLAME; }
        case ULTIMATE: { return select(S_FLAME, S_SPARKLE, x > 0.5); }
        case BONES: { return select(S_BONE, S_CHUNK, x > 0.7); }
        case CURSE: { return select(S_RUNE, S_WISP, x > 0.5); }
        case WARD: { return S_RUNE; }
        case PACT: { return select(S_WISP, S_SKULL, x > 0.88); }
        case IMPACT: { return select(S_SHARD, S_SPARKLE, x > 0.6); }
        case EMBER: { return S_FLAME; }
        case CRIT: { return S_SHARD; }
        case PLATE: { return S_CHUNK; }
        case DRIFT: { return select(S_CHUNK, S_SHARD, x > 0.7); }
        case SHOUT: { return S_RING; }
        case CAGE: { return S_SHARD; }
        case SHARDS: { return S_SHARD; }
        case COUNTER: { return S_CROSS; }
        case NAME: { return S_CHEVRON; }
        case BRAND: { return select(S_RUNE, S_CROSS, x > 0.5); }
        case INFLOW: { return S_FLAME; }
        case FINGERS: { return S_BONE; }
        case WHISPER: { return select(S_WISP, S_SKULL, x > 0.93); }
        case ROTTING: { return select(S_SPORES, S_DROP, x > 0.5); }
        case TETHER: { return S_RING; }
        case SHADE: { return S_CHUNK; }
        case COINS: { return S_COIN; }
        case RISEUP: { return S_SPARKLE; }
        case CRESCENT: { return select(S_BLADE, S_CHUNK, x > 0.8); }
        case SAND: { return select(S_CHUNK, S_SPARKLE, x > 0.9); }
        case GUST: { return select(S_WISP, S_RING, x > 0.8); }
        case IRON: { return select(S_SHARD, S_CHUNK, x > 0.8); }
        case SIPHON: { return select(S_DROP, S_WISP, x > 0.85); }
        case STREAK: { return select(S_BLADE, S_SPARKLE, x > 0.85); }
        case BUBBLES: { return select(S_RING, S_DROP, x > 0.75); }
        case DROPS: { return select(S_DROP, S_CHUNK, x > 0.8); }
        case STARS: { return S_SPARKLE; }
        case MIRE: { return select(S_CHEVRON, S_DROP, x > 0.7); }
        case WEAK: { return S_CROSS; }
        default: { return S_DOT; }
    }
}

// how much bigger a shape is than the dot it replaces: the kinds that throw hundreds of particles stay small, or they would fill the screen
fn grow(kind: u32) -> f32 {
    switch kind {
        case ULTIMATE, WARD, PACT, BLAZE, CRESCENT: { return 1.3; }
        case BONES, PLATE, SHOUT, CAGE, COUNTER, BRAND, FINGERS, SHADE, COINS, RISEUP, CRIT, SHARDS, INFLOW, CURSE, SAND, GUST, IRON, SIPHON, STREAK, BUBBLES, DROPS, STARS, MIRE, WEAK: { return 1.8; }
        default: { return 2.6; }
    }
}

// shapes that have a top (a flame, a drop, an arrow) stand up; the others tumble
fn stands(frame: f32) -> bool {
    return frame == S_FLAME || frame == S_DROP || frame == S_CHEVRON || frame == S_SKULL || frame == S_RUNE || frame == S_WISP;
}

fn sphere(a: f32, b: f32) -> vec3<f32> {
    let y = b * 2.0 - 1.0;
    let r = sqrt(max(0.0, 1.0 - y * y));
    return vec3<f32>(cos(a * 6.2831853) * r, y, sin(a * 6.2831853) * r);
}

fn fire(heat: f32) -> vec3<f32> {
    return mix(vec3<f32>(0.5, 0.06, 0.03), vec3<f32>(1.15, 0.62, 0.12), heat * heat);
}

fn spawn(in: SpawnInput) -> FightPoint {
    var p = in.particle;
    let a = random(in.seed);
    let b = random(in.seed ^ 0x31u);
    let c = random(in.seed ^ 0x32u);
    let d = random(in.seed ^ 0x33u);
    // the kind is in the low byte of `emit_user`; the amount of the newer kinds is in the rest, in sixteenths (a direction of no length cannot carry it)
    // bit 31 of the plain kinds: a small scene (the forge's stage, where a centimetre is two of the world): the particles are a tenth of the size and fly and fall slowly
    let kind = in.emit_user & 255u;
    let small = (in.emit_user >> 31u) == 1u && kind < 43u;
    let user = select(in.emit_user, in.emit_user & 0x7fffffffu, small);
    let amt = f32(user >> 8u) / 16.0;
    let amount = length(in.emit_normal);
    let towards = in.emit_normal / max(amount, 0.001) * step(0.05, amount);
    let out = sphere(a, b);
    let tint_size = f32((user >> 8u) & 1023u) / 16.0;
    let tint_shape = (user >> 18u) & 3u;
    let tint = vec3<f32>(f32((user >> 20u) & 15u), f32((user >> 24u) & 15u), f32((user >> 28u) & 15u)) / 15.0;
    let flat = normalize(vec3<f32>(out.x, 0.02, out.z));
    p.pos = in.emit_position;
    var pull = 1.0;
    switch kind {
        case HIT: {
            p.vel = (towards * 3.0 + out * 3.2 + vec3<f32>(0.0, 2.2, 0.0)) * (0.4 + c);
            p.life = 0.22 + 0.22 * d;
            p.size = 0.1 + 0.1 * d;
            p.color = vec4<f32>(mix(vec3<f32>(1.2, 1.05, 0.5), vec3<f32>(0.45, 0.03, 0.05), step(0.55, c)), 1.0);
        }
        case SLASH: {
            // an arc in front of who strikes, from their right to their left
            let turn = (f32(in.index % 34u) / 33.0 - 0.5) * 2.3;
            let ahead = normalize(vec3<f32>(towards.x, 0.0, towards.z));
            let side = vec3<f32>(ahead.z, 0.0, -ahead.x);
            let blade = ahead * cos(turn) + side * sin(turn);
            p.pos += blade * (0.95 + 0.5 * d) * amount + vec3<f32>(0.0, 0.15 - 0.22 * turn, 0.0);
            p.vel = (ahead * -sin(turn) + side * cos(turn)) * -1.6;
            p.life = 0.1 + 0.09 * c;
            p.size = 0.15 * amount;
            p.color = vec4<f32>(vec3<f32>(1.1, 1.05, 0.8), 1.0);
            pull = 0.0;
        }
        case DUST: {
            p.vel = (flat * 2.4 + vec3<f32>(0.0, 0.9, 0.0) - towards * 1.5) * (0.3 + c);
            p.life = 0.35 + 0.4 * d;
            p.size = 0.2 + 0.22 * d;
            p.color = vec4<f32>(mix(vec3<f32>(0.28, 0.2, 0.12), vec3<f32>(0.5, 0.4, 0.26), c), 1.0);
            pull = 0.12;
        }
        case SPORES: {
            p.pos += out * 0.7;
            p.vel = (out * 1.1 + vec3<f32>(0.0, 0.7, 0.0)) * (0.3 + c);
            p.life = 0.9 + 0.9 * d;
            p.size = 0.09 + 0.08 * d;
            p.color = vec4<f32>(mix(vec3<f32>(0.3, 0.6, 0.1), vec3<f32>(0.75, 0.9, 0.3), c), 1.0);
            pull = 0.02;
        }
        case MOSS: {
            p.pos += out * 0.5;
            p.vel = (out * 1.8 + vec3<f32>(0.0, 2.6, 0.0)) * (0.4 + c);
            p.life = 0.5 + 0.4 * d;
            p.size = 0.12 + 0.12 * d;
            p.color = vec4<f32>(select(fire(d), vec3<f32>(0.16, 0.3, 0.07), c < 0.5), 1.0);
            pull = 0.6;
        }
        case SPARK: {
            p.pos += towards * 0.2;
            p.vel = (towards * 7.0 * c + out * 2.6 + vec3<f32>(0.0, 1.0, 0.0)) * (0.5 + 0.5 * d);
            p.life = 0.18 + 0.25 * d;
            p.size = 0.16 + 0.18 * d;
            p.color = vec4<f32>(fire(d), 1.0);
            pull = -0.2;
        }
        case BLAZE: {
            let ring = sqrt(c) * 2.5;
            p.pos += flat * ring * 0.35;
            p.vel = flat * ring * 1.6 + vec3<f32>(0.0, 2.0 + 4.0 * d * (1.0 - c), 0.0);
            p.life = 0.35 + 0.45 * d;
            p.size = 0.36 + 0.4 * d;
            p.color = vec4<f32>(fire(1.0 - c * 0.8), 1.0);
            pull = -0.3;
        }
        case BONES: {
            // pale dust and splinters that climb out of the ground
            p.pos += flat * (0.2 + 0.9 * c);
            p.vel = vec3<f32>(flat.x * 0.5, 2.0 + 3.0 * d, flat.z * 0.5);
            p.life = 0.5 + 0.5 * c;
            p.size = 0.1 + 0.12 * d;
            p.color = vec4<f32>(mix(vec3<f32>(0.95, 0.9, 0.72), vec3<f32>(0.5, 1.0, 0.7), step(0.8, c)), 1.0);
            pull = 0.1;
        }
        case CURSE: {
            // green and violet that twist up
            p.pos += out * 0.35;
            p.vel = vec3<f32>(out.x * 0.8, 1.6 + 2.2 * d, out.z * 0.8);
            p.life = 0.6 + 0.6 * c;
            p.size = 0.12 + 0.1 * d;
            p.color = vec4<f32>(mix(vec3<f32>(0.25, 1.0, 0.45), vec3<f32>(0.55, 0.2, 0.8), step(0.5, c)), 1.0);
            pull = -0.1;
        }
        case WARD: {
            // a flat ring of red and gold that runs out
            p.pos += flat * 0.3;
            p.vel = flat * (4.0 + 5.0 * c) * (0.5 + amount * 0.5) + vec3<f32>(0.0, 0.4 + 1.4 * d, 0.0);
            p.life = 0.4 + 0.35 * d;
            p.size = 0.22 + 0.2 * c;
            p.color = vec4<f32>(mix(vec3<f32>(1.1, 0.25, 0.12), vec3<f32>(1.1, 0.8, 0.3), step(0.6, d)), 1.0);
            pull = 0.0;
        }
        case PACT: {
            // a green pillar with black in it, from the ground to the sky
            p.pos += flat * 0.5 * c;
            p.vel = vec3<f32>(flat.x * 0.6, 5.0 + 8.0 * d, flat.z * 0.6);
            p.life = 0.5 + 0.5 * c;
            p.size = 0.3 + 0.4 * c;
            p.color = vec4<f32>(mix(vec3<f32>(0.2, 1.1, 0.5), vec3<f32>(0.08, 0.02, 0.15), step(0.55, d)), 1.0);
            pull = -0.1;
        }
        case IMPACT: {
            // a landed blow: a white blob where it hit, and bright rays that shoot out and die at once
            let core = step(f32(in.index % 7u), 0.5);
            p.pos += towards * 0.15;
            p.vel = mix((towards * 5.5 * c + out * 7.5) * (0.6 + 0.6 * d) + vec3<f32>(0.0, 1.5, 0.0), vec3<f32>(0.0), core);
            p.life = mix(0.12 + 0.12 * d, 0.1, core);
            p.size = mix(0.22 + 0.14 * c, 0.9 + 0.3 * c, core) * (0.8 + 0.4 * amount);
            p.color = vec4<f32>(mix(vec3<f32>(1.2, 1.15, 0.8), vec3<f32>(1.3, 1.3, 1.25), core), 1.0);
            pull = 0.0;
        }
        case EMBER: {
            // golden sparks that drift up from a drop of life
            p.pos += flat * 0.25 * c + vec3<f32>(0.0, 0.2 * d, 0.0);
            p.vel = vec3<f32>(flat.x * 0.4, 1.2 + 1.6 * d, flat.z * 0.4);
            p.life = 0.5 + 0.5 * c;
            p.size = 0.09 + 0.1 * d;
            p.color = vec4<f32>(mix(vec3<f32>(1.2, 0.7, 0.15), vec3<f32>(1.25, 1.1, 0.5), d), 1.0);
            pull = -0.05;
        }
        case MARK: {
            // a soft point of light on a weak spot; sent every frame, so it reads as a steady glow
            p.vel = vec3<f32>(0.0, 0.0, 0.0);
            p.life = 0.2;
            p.size = 0.2 * amount;
            p.color = vec4<f32>(1.15, 1.0, 0.55, 1.0);
            pull = 0.0;
        }
        case CRIT: {
            // a landed critical: thin gold rays, fast and far, over a white flash
            let core = step(f32(in.index % 10u), 0.5);
            p.pos += towards * 0.1;
            p.vel = mix(out * (9.0 + 8.0 * c) + towards * 4.0 + vec3<f32>(0.0, 1.5, 0.0), vec3<f32>(0.0), core);
            p.life = mix(0.16 + 0.2 * d, 0.14, core);
            p.size = mix(0.07 + 0.07 * c, 1.1, core);
            p.color = vec4<f32>(mix(vec3<f32>(1.3, 1.0, 0.3), vec3<f32>(1.4, 1.4, 1.3), core), 1.0);
            pull = 0.2;
        }
        case PLATE: {
            // a shield stands up in front: a disc of steel with a bright rim, across the way it faces
            let ahead = normalize(vec3<f32>(towards.x, 0.0, towards.z) + vec3<f32>(0.0001, 0.0, 0.0001));
            let side = vec3<f32>(ahead.z, 0.0, -ahead.x);
            let turn = a * 6.2831853;
            let rim = step(0.6, d);
            let rad = mix(sqrt(b), 1.0, rim);
            p.pos += ahead * (0.8 - 0.45 * rad * rad + 0.12 * (c - 0.5)) * amt + side * cos(turn) * rad * 0.75 * amt + vec3<f32>(0.0, sin(turn) * rad * 0.95 * amt, 0.0);
            p.vel = ahead * 0.9;
            p.life = 0.42;
            p.size = mix(0.1, 0.14, rim);
            p.color = vec4<f32>(mix(vec3<f32>(0.4, 0.65, 1.05), vec3<f32>(1.35, 1.35, 1.45), rim), 1.0);
            pull = 0.0;
        }
        case DRIFT: {
            // dust kicked up behind a rush, and a few thin streaks of speed
            let streak = step(0.8, c);
            p.pos += flat * 0.3 * d + vec3<f32>(0.0, 0.1, 0.0);
            p.vel = mix(flat * 1.0 + vec3<f32>(0.0, 0.8 + 0.8 * b, 0.0) - towards * 1.5, vec3<f32>(0.0, 0.3, 0.0) - towards * 7.0, streak) * (0.4 + 0.6 * d);
            p.life = mix(0.5 + 0.5 * d, 0.18, streak);
            p.size = mix(0.28 + 0.3 * b, 0.09, streak);
            p.color = vec4<f32>(mix(mix(vec3<f32>(0.42, 0.32, 0.2), vec3<f32>(0.7, 0.58, 0.4), a), vec3<f32>(1.25, 1.25, 1.15), streak), 1.0);
            pull = 0.05;
        }
        case SHOUT: {
            // three crisp rings run out, one over the other: a cry
            let layer = in.index % 3u;
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * 0.5 + vec3<f32>(0.0, 0.2 + 0.6 * f32(layer), 0.0);
            p.vel = way * (8.5 + 1.8 * f32(layer)) * amt;
            p.life = 0.5 + 0.1 * f32(layer);
            p.size = 0.17;
            p.color = vec4<f32>(mix(vec3<f32>(1.25, 0.22, 0.08), vec3<f32>(1.35, 0.95, 0.6), f32(layer) / 2.0), 1.0);
            pull = 0.0;
        }
        case CAGE: {
            // bars of steel light round the hero, from the ground up: a guard on every side
            let turn = a * 6.2831853;
            p.pos += vec3<f32>(cos(turn), 0.0, sin(turn)) * 1.3 * amt + vec3<f32>(0.0, 2.0 * b, 0.0);
            p.vel = vec3<f32>(0.0, 0.5 + 0.8 * c, 0.0);
            p.life = 0.5;
            p.size = 0.12 + 0.07 * d;
            p.color = vec4<f32>(mix(mix(vec3<f32>(0.45, 0.7, 1.15), vec3<f32>(1.0, 0.85, 0.45), 1.0 - b), vec3<f32>(1.35, 1.35, 1.45), step(0.85, d)), 1.0);
            pull = 0.0;
        }
        case SHARDS: {
            // a guard shatters: sharp pieces of steel and red that fall
            p.vel = (towards * 2.5 + out * 5.0 + vec3<f32>(0.0, 3.0, 0.0)) * (0.5 + 0.6 * c);
            p.life = 0.7 + 0.4 * d;
            p.size = 0.2 + 0.2 * b;
            p.color = vec4<f32>(mix(mix(vec3<f32>(0.7, 0.82, 1.05), vec3<f32>(1.35, 1.35, 1.4), step(0.5, c)), vec3<f32>(1.15, 0.18, 0.1), step(0.75, a)), 1.0);
            pull = 1.1;
        }
        case COUNTER: {
            // a cross of light with a white heart: the blow is given back
            let ahead = normalize(vec3<f32>(towards.x, 0.0, towards.z) + vec3<f32>(0.0001, 0.0, 0.0001));
            let side = vec3<f32>(ahead.z, 0.0, -ahead.x);
            let core = step(f32(in.index % 8u), 0.5);
            let arm = in.index % 4u;
            var axis = side;
            if arm == 1u { axis = -side; }
            if arm == 2u { axis = vec3<f32>(0.0, 1.0, 0.0); }
            if arm == 3u { axis = vec3<f32>(0.0, -1.0, 0.0); }
            p.vel = mix(axis * (13.0 + 8.0 * c) * amt, vec3<f32>(0.0), core);
            p.life = mix(0.2 + 0.1 * d, 0.14, core);
            p.size = mix(0.14 + 0.07 * c, 1.0, core) * (0.7 + 0.3 * amt);
            p.color = vec4<f32>(mix(vec3<f32>(1.35, 1.15, 0.55), vec3<f32>(1.4, 1.4, 1.35), core), 1.0);
            pull = 0.0;
        }
        case NAME: {
            // a beam of red and gold over the named foe, from its head up, and a ring of embers on the ground
            let ring = step(f32(in.index % 3u), 0.5);
            let turn = a * 6.2831853;
            let beam = vec3<f32>(0.4 * (a - 0.5), 3.2 * b, 0.4 * (c - 0.5));
            p.pos += mix(beam, vec3<f32>(cos(turn), -1.7, sin(turn)) * vec3<f32>(1.6, 1.0, 1.6), ring);
            p.vel = vec3<f32>(0.0, 0.6, 0.0);
            p.life = 0.5;
            p.size = mix(0.13, 0.1, ring);
            p.color = vec4<f32>(mix(mix(vec3<f32>(1.7, 0.1, 0.05), vec3<f32>(1.7, 1.3, 0.3), b), vec3<f32>(1.6, 0.12, 0.05), ring), 1.0);
            pull = 0.0;
        }
        case BRAND: {
            // a black sigil on the ground under the foe: a ring and a cross, edged in violet
            let k = in.index % 4u;
            let turn = a * 6.2831853;
            let t = b * 2.0 - 1.0;
            var spot = vec3<f32>(cos(turn), 0.0, sin(turn)) * 1.4;
            if k == 1u { spot = vec3<f32>(t, 0.0, t) * 1.05; }
            if k == 2u { spot = vec3<f32>(t, 0.0, -t) * 1.05; }
            p.pos += spot;
            p.vel = vec3<f32>(0.0, 0.3, 0.0);
            p.life = 0.5;
            p.size = 0.11;
            p.color = vec4<f32>(mix(vec3<f32>(0.04, 0.0, 0.08), vec3<f32>(0.75, 0.2, 1.3), step(0.5, d)), 1.0);
            pull = 0.0;
        }
        case INFLOW: {
            // flames that come to the hero from all sides and climb round them: the fire is borrowed
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * 1.2 + vec3<f32>(0.0, 0.1 + 0.3 * c, 0.0);
            p.vel = -way * 1.6 + vec3<f32>(-way.z, 0.0, way.x) * 2.0 + vec3<f32>(0.0, 2.2 + 1.5 * d, 0.0);
            p.life = 0.7 + 0.4 * d;
            p.size = 0.13 + 0.1 * c;
            p.color = vec4<f32>(fire(0.5 + 0.5 * d), 1.0);
            pull = -0.25;
        }
        case FINGERS: {
            // five hands of bone climb out of the ground round a foe and hold on
            let k = in.index % 5u;
            let turn = (f32(k) + 0.15 * a) / 5.0 * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            let tall = 1.6 + 0.8 * f32(k % 2u);
            p.pos += way * 1.2 * amt * (1.0 - 0.3 * b * b);
            p.vel = vec3<f32>(0.0, tall * 2.4 * b, 0.0) - way * 0.4 * b;
            p.life = 1.6 + 0.4 * c;
            p.size = 0.15 - 0.06 * b;
            p.color = vec4<f32>(mix(vec3<f32>(1.25, 1.2, 1.0), vec3<f32>(0.55, 1.1, 0.7), step(0.88, b)), 1.0);
            pull = 0.0;
        }
        case WHISPER: {
            // cold pale wisps from the dead, and a slow ring on the ground like a circle of runes
            let ring = step(f32(in.index % 4u), 0.5);
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += mix(out * 0.35 + vec3<f32>(0.0, 0.2, 0.0), way * 0.3 + vec3<f32>(0.0, 0.05, 0.0), ring);
            p.vel = mix(vec3<f32>(out.x * 0.5, 0.7 + 0.9 * c, out.z * 0.5) + towards * 2.2, way * 1.8, ring);
            p.life = mix(1.2 + 0.8 * d, 1.1, ring);
            p.size = mix(0.2 + 0.16 * b, 0.08, ring);
            p.color = vec4<f32>(mix(vec3<f32>(0.7, 0.95, 1.1), vec3<f32>(0.95, 1.0, 1.25), c), 1.0);
            pull = -0.03;
        }
        case ROTTING: {
            // spores that float up and dark drops that fall: it is rotting
            let drip = step(0.5, c);
            p.pos += mix(out * 0.5, flat * 0.35 + vec3<f32>(0.0, 0.3 + 0.4 * b, 0.0), drip);
            p.vel = mix((out * 0.8 + vec3<f32>(0.0, 0.8, 0.0)) * (0.3 + d), vec3<f32>(flat.x * 0.3, -0.5, flat.z * 0.3), drip);
            p.life = 0.8;
            p.size = mix(0.12 + 0.08 * b, 0.12, drip);
            p.color = vec4<f32>(mix(mix(vec3<f32>(0.55, 0.8, 0.05), vec3<f32>(0.95, 0.9, 0.15), d), vec3<f32>(0.12, 0.18, 0.02), drip), 1.0);
            pull = mix(-0.02, 1.2, drip);
        }
        case TETHER: {
            // beads of red and violet on the cord that joins two bodies; a big `amt` is a pulse of white along it
            let pulse = step(1.5, amt);
            p.pos += out * 0.04;
            p.vel = vec3<f32>(0.0, 0.3, 0.0) + out * 0.2;
            p.life = 0.35;
            p.size = 0.12 + 0.05 * c + 0.1 * pulse;
            p.color = vec4<f32>(mix(mix(vec3<f32>(1.2, 0.15, 0.35), vec3<f32>(0.8, 0.3, 1.2), step(0.5, d)), vec3<f32>(1.4, 1.3, 1.4), pulse), 1.0);
            pull = 0.0;
        }
        case SHADE: {
            // a standing shape, black with a violet edge, that comes apart slowly: what the hero left behind
            let h = b * 1.9 * min(1.0, amt * 1.2);
            p.pos += flat * (0.28 + 0.1 * sin(h * 3.0)) * sqrt(c) + vec3<f32>(0.0, h, 0.0);
            p.vel = vec3<f32>(0.0, 0.2, 0.0) + flat * 0.1 - towards * 1.2;
            p.life = 1.3 + 0.5 * d;
            p.size = 0.22;
            p.color = vec4<f32>(mix(vec3<f32>(0.05, 0.0, 0.1), vec3<f32>(0.45, 0.2, 0.9), step(0.85, d)), 1.0);
            pull = 0.0;
        }
        case COINS: {
            // gold chips that fly and fall, and a dark red shock ring: the debt is paid out
            let ring = step(0.7, c);
            p.pos += mix(vec3<f32>(0.0), flat * 0.4, ring);
            p.vel = mix((towards * 5.0 + out * 4.0 + vec3<f32>(0.0, 4.5, 0.0)) * (0.5 + 0.5 * d), flat * 8.0 * amt, ring);
            p.life = mix(0.8 + 0.3 * b, 0.4, ring);
            p.size = mix(0.16, 0.3, ring);
            p.color = vec4<f32>(mix(mix(vec3<f32>(1.3, 0.95, 0.2), vec3<f32>(1.4, 1.2, 0.6), b), mix(vec3<f32>(0.7, 0.04, 0.04), vec3<f32>(0.1, 0.0, 0.02), step(0.5, d)), ring), 1.0);
            pull = mix(1.0, 0.0, ring);
        }
        case RISEUP: {
            // gold motes that rise from the ground round the hero, and a soft gold wave: heart given back
            let wave = step(0.65, c);
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += mix(way * (0.4 + 1.2 * sqrt(b)), vec3<f32>(0.0, 0.1, 0.0), wave);
            p.vel = mix(vec3<f32>(0.0, 3.0 + 3.0 * d, 0.0) - way * 0.3, way * 3.4 * amt, wave);
            p.life = mix(0.7 + 0.5 * d, 0.6, wave);
            p.size = mix(0.1 + 0.08 * d, 0.2, wave);
            p.color = vec4<f32>(mix(mix(vec3<f32>(1.2, 0.85, 0.25), vec3<f32>(1.4, 1.35, 1.0), d), vec3<f32>(1.0, 0.75, 0.3), wave), 1.0);
            pull = 0.0;
        }
        case CRESCENT: {
            // a wide cut, nearly half a circle, orange to white, with dust where the blade passed
            let ahead = normalize(vec3<f32>(towards.x, 0.0, towards.z) + vec3<f32>(0.0001, 0.0, 0.0001));
            let side = vec3<f32>(ahead.z, 0.0, -ahead.x);
            let dusty = step(f32(in.index % 5u), 0.5);
            let turn = (f32(in.index % 46u) / 45.0 - 0.5) * 3.4;
            let blade = ahead * cos(turn) + side * sin(turn);
            let reach = (1.4 + 0.9 * d) * amt;
            p.pos += mix(blade * reach + vec3<f32>(0.0, 0.1 + 0.15 * cos(turn), 0.0), blade * reach * 0.8 - vec3<f32>(0.0, 1.0, 0.0), dusty);
            p.vel = mix((ahead * -sin(turn) + side * cos(turn)) * -2.0, vec3<f32>(0.0, 0.7, 0.0), dusty);
            p.life = mix(0.14 + 0.1 * c, 0.5 + 0.3 * c, dusty);
            p.size = mix(0.2, 0.3, dusty) * amt;
            p.color = vec4<f32>(mix(mix(vec3<f32>(1.4, 0.55, 0.12), vec3<f32>(1.35, 1.1, 0.6), (turn + 1.7) / 3.4), vec3<f32>(0.45, 0.35, 0.22), dusty), 1.0);
            pull = mix(0.0, 0.1, dusty);
        }
        case SAND: {
            // a fistful of sand thrown ahead: it fans out in a cone, tan and pale, and falls
            let ahead = normalize(vec3<f32>(towards.x, 0.0, towards.z) + vec3<f32>(0.0001, 0.0, 0.0001));
            let side = vec3<f32>(ahead.z, 0.0, -ahead.x);
            let fan = (c - 0.5) * 0.9;
            let way = ahead * cos(fan) + side * sin(fan);
            p.pos += vec3<f32>(0.0, 1.1 + 0.2 * b, 0.0) + ahead * 0.3;
            p.vel = (way * (5.0 + 5.0 * d) + vec3<f32>(0.0, 0.6 + 1.2 * b, 0.0)) * amt;
            p.life = 0.5 + 0.5 * d;
            p.size = 0.055 + 0.04 * b;
            p.color = vec4<f32>(mix(vec3<f32>(0.62, 0.42, 0.16), vec3<f32>(0.85, 0.65, 0.3), step(0.6, b)), 1.0);
            pull = 0.7;
        }
        case GUST: {
            // pale green and white wisps wound round the hero that climb: a deep breath taken
            let turn = a * 6.2831853 + b * 2.0;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            let low = b;
            p.pos += way * (0.9 + 0.5 * c) + vec3<f32>(0.0, 0.1 + 1.6 * low, 0.0);
            p.vel = -way * (1.5 + 0.8 * d) + vec3<f32>(-way.z, 0.0, way.x) * 2.4 + vec3<f32>(0.0, 0.9, 0.0);
            p.life = 0.7 + 0.4 * d;
            p.size = 0.14 + 0.1 * c;
            p.color = vec4<f32>(mix(vec3<f32>(0.55, 1.1, 0.8), vec3<f32>(1.2, 1.35, 1.25), d), 1.0);
            pull = -0.03;
        }
        case IRON: {
            // grey plates that gather out of the air onto the body and flash silver: the skin hardens
            let start = flat * (1.1 + 0.8 * c) + vec3<f32>(0.0, 0.2 + 1.5 * b, 0.0);
            p.pos += start;
            p.vel = -start * (1.6 + 0.6 * d) * amt;
            p.life = 0.5 + 0.25 * d;
            p.size = 0.06 + 0.04 * c;
            p.color = vec4<f32>(mix(vec3<f32>(0.3, 0.33, 0.4), vec3<f32>(0.72, 0.78, 0.9), step(0.8, d)), 1.0);
            pull = 0.0;
        }
        case SIPHON: {
            // violet drops pulled from the foe towards the hero (`towards` runs from the foe to the hero)
            let drop = out * 0.35 + vec3<f32>(0.0, 0.9 + 0.5 * b, 0.0);
            p.pos += drop;
            p.vel = (towards * (5.5 + 3.0 * c) + vec3<f32>(0.0, 0.8, 0.0) + out * 0.8) * amt;
            p.life = 0.6 + 0.3 * d;
            p.size = 0.1 + 0.08 * b;
            p.color = vec4<f32>(mix(vec3<f32>(0.6, 0.15, 1.0), vec3<f32>(1.2, 0.35, 0.7), step(0.6, d)), 1.0);
            pull = 0.0;
        }
        case STREAK: {
            // thin pale lines left behind the feet, flying back and fading: the legs go faster (`towards` is the way the hero runs)
            let ahead = normalize(vec3<f32>(towards.x, 0.0, towards.z) + vec3<f32>(0.0001, 0.0, 0.0001));
            let side = vec3<f32>(ahead.z, 0.0, -ahead.x);
            p.pos += side * (c - 0.5) * 0.9 + vec3<f32>(0.0, 0.1 + 0.9 * b, 0.0) - ahead * 0.2;
            p.vel = -ahead * (3.0 + 3.0 * d) + vec3<f32>(0.0, 0.2, 0.0);
            p.life = 0.3 + 0.2 * d;
            p.size = 0.12 + 0.08 * b;
            p.color = vec4<f32>(mix(vec3<f32>(0.7, 1.15, 0.9), vec3<f32>(1.3, 1.35, 1.3), step(0.6, d)), 1.0);
            pull = 0.0;
        }
        case BUBBLES: {
            // green bubbles that wobble up from the body and burst: poison
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * (0.2 + 0.35 * sqrt(c)) + vec3<f32>(0.0, 0.2 + 1.2 * b, 0.0);
            p.vel = way * 0.15 + vec3<f32>(0.0, 0.7 + 0.8 * d, 0.0);
            p.life = 0.8 + 0.5 * d;
            p.size = 0.12 + 0.09 * c;
            p.color = vec4<f32>(mix(vec3<f32>(0.3, 0.75, 0.1), vec3<f32>(0.75, 1.1, 0.3), d), 1.0);
            pull = -0.05;
        }
        case DROPS: {
            // dark red drops that fall from a wound; a big `amt` is a splash that stays on the ground (the trail)
            let ground = step(1.5, amt);
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += mix(way * 0.25 * c + vec3<f32>(0.0, 0.4 + 0.8 * b, 0.0), way * (0.4 + 0.55 * c) + vec3<f32>(0.0, 0.03, 0.0), ground);
            p.vel = mix(way * 0.4 * d + vec3<f32>(0.0, 0.3, 0.0), vec3<f32>(0.0), ground);
            p.life = mix(0.7 + 0.3 * d, 2.2 + 0.8 * d, ground);
            p.size = mix(0.13 + 0.07 * b, 0.16 + 0.1 * b, ground);
            p.color = vec4<f32>(mix(vec3<f32>(0.85, 0.06, 0.08), vec3<f32>(0.45, 0.02, 0.04), step(0.5, d)), 1.0);
            pull = mix(1.5, 0.0, ground);
        }
        case STARS: {
            // yellow stars circling the head: the script spawns them round the circle (`towards` is where on it)
            let ahead = normalize(vec3<f32>(towards.x, 0.0, towards.z) + vec3<f32>(0.0001, 0.0, 0.0001));
            let side = vec3<f32>(ahead.z, 0.0, -ahead.x);
            p.pos += ahead * (0.7 + 0.06 * c);
            p.vel = side * 2.0 + vec3<f32>(0.0, 0.1, 0.0);
            p.life = 0.36;
            p.size = 0.11 + 0.04 * b;
            p.color = vec4<f32>(mix(vec3<f32>(1.0, 0.9, 0.5), vec3<f32>(1.1, 1.05, 0.85), step(0.5, d)), 1.0);
            pull = 0.0;
        }
        case MIRE: {
            // blue-grey chevrons that sink down the body: everything is heavy
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * (0.3 + 0.3 * c) + vec3<f32>(0.0, 0.5 + 1.0 * b, 0.0);
            p.vel = way * 0.1 + vec3<f32>(0.0, -0.9 - 0.5 * d, 0.0);
            p.life = 0.7 + 0.3 * d;
            p.size = 0.2 + 0.08 * c;
            p.color = vec4<f32>(mix(vec3<f32>(0.45, 0.65, 1.0), vec3<f32>(0.75, 0.9, 1.05), d), 1.0);
            pull = 0.0;
        }
        case WEAK: {
            // red crosses that pulse out of the body and hang over it: it takes more
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * (0.25 + 0.3 * c) + vec3<f32>(0.0, 0.7 + 0.9 * b, 0.0);
            p.vel = way * 0.5 + vec3<f32>(0.0, 0.25, 0.0);
            p.life = 0.55;
            p.size = 0.28 + 0.07 * d;
            p.color = vec4<f32>(mix(vec3<f32>(0.9, 0.1, 0.1), vec3<f32>(0.6, 0.04, 0.08), step(0.5, d)), 1.0);
            pull = 0.0;
        }
        case MOTE: {
            // sparks, flames or drops in a flat disc that drift up: a mantle, a sphere, the floor of a disc
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * (tint_size * sqrt(b)) + vec3<f32>(0.0, 0.1 + 0.9 * c * min(tint_size, 1.2), 0.0);
            p.vel = vec3<f32>(0.0, 0.5 + 0.8 * d, 0.0) + way * 0.15;
            p.life = 0.7 + 0.5 * d;
            p.size = 0.12 + 0.07 * c;
            pull = -0.25;
        }
        case BOLT: {
            // a streak that flies to where `towards` points and is gone when it arrives (the size is how far)
            let speed = 20.0;
            p.pos += vec3<f32>(b - 0.5, c - 0.3, d - 0.5) * 0.12;
            p.vel = towards * speed * (0.75 + 0.5 * a) + vec3<f32>(b - 0.5, c - 0.5, d - 0.5) * 0.8;
            p.life = max(tint_size, 0.5) / speed * (0.9 + 0.2 * d);
            p.size = 0.14 + 0.08 * c;
            pull = 0.0;
        }
        case RIM: {
            // the edge of a ring on the ground: the shape of a disc, a ring, a wall of fire
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * tint_size + vec3<f32>(0.0, 0.05, 0.0);
            p.vel = vec3<f32>(0.0, 0.5 + 0.9 * c, 0.0) + way * 0.2 * (b - 0.5);
            p.life = 0.6 + 0.4 * d;
            p.size = 0.13 + 0.06 * b;
            pull = -0.3;
        }
        case SWIRL: {
            // the force that spins: they circle the middle and climb
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            let ring = tint_size * (0.35 + 0.65 * b);
            p.pos += way * ring + vec3<f32>(0.0, 0.1 * c, 0.0);
            p.vel = vec3<f32>(-way.z, 0.0, way.x) * (2.5 + 1.5 * ring) + vec3<f32>(0.0, 0.8 + 0.6 * d, 0.0);
            p.life = 0.7 + 0.3 * d;
            p.size = 0.12 + 0.06 * c;
            pull = 0.0;
        }
        case SCATTER: {
            // the force that spreads: out from the middle to the edge of the area
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += vec3<f32>(0.0, 0.15 + 0.3 * c, 0.0);
            p.vel = way * tint_size * (1.8 + 1.5 * b) + vec3<f32>(0.0, 0.5 * d, 0.0);
            p.life = 0.5 + 0.25 * d;
            p.size = 0.14 + 0.07 * c;
            pull = 0.0;
        }
        case GATHER: {
            // the force that concentrates: from the edge in to the middle
            let turn = a * 6.2831853;
            let way = vec3<f32>(cos(turn), 0.0, sin(turn));
            p.pos += way * tint_size * (0.7 + 0.3 * b) + vec3<f32>(0.0, 0.15 + 0.3 * c, 0.0);
            p.vel = -way * tint_size * 2.0;
            p.life = 0.45 + 0.2 * d;
            p.size = 0.13 + 0.06 * c;
            pull = 0.0;
        }
        default: {
            // a ring of fire that runs out, and a pillar in the middle
            let pillar = step(0.72, d);
            p.pos += flat * 0.4;
            p.vel = mix(flat * (9.0 + 5.0 * c) + vec3<f32>(0.0, 1.5 * d, 0.0), out * 0.9 + vec3<f32>(0.0, 5.0 + 7.0 * c, 0.0), pillar);
            p.life = 0.55 + 0.5 * c;
            p.size = 0.4 + 0.5 * c;
            p.color = vec4<f32>(fire(0.3 + 0.7 * d), 1.0);
            pull = -0.15;
        }
    }
    // the pictures of the techniques are bigger than the sparks of a blow, so that they read from the camera
    if kind >= PLATE && kind < MOTE { p.size = p.size * 2.0; }
    // most of the particles are its shape, drawn big enough to be read from the camera; the rest stay fine dots, the grit between them
    let shaped = random(in.seed ^ 0x37u) < 0.7 && kind != MARK;
    p.frame = select(S_DOT, shape_of(kind, random(in.seed ^ 0x34u), d), shaped);
    if shaped { p.size = p.size * grow(kind); }
    if kind >= MOTE {
        // the Hour's colour, brighter in the middle of the life; most are one shape of the Hour (spark, flame, drop, wisp), the rest grit
        p.color = vec4<f32>(tint * (0.75 + 0.3 * random(in.seed ^ 0x38u)), 1.0);
        let glyph = select(select(select(S_SPARKLE, S_FLAME, tint_shape == 1u), S_DROP, tint_shape == 2u), S_WISP, tint_shape == 3u);
        p.frame = select(S_DOT, glyph, random(in.seed ^ 0x39u) < 0.85);
        p.size = p.size * select(1.0, 1.5, p.frame != S_DOT);
    }
    p.turn = select(random(in.seed ^ 0x35u) * 6.2831853, (random(in.seed ^ 0x35u) - 0.5) * 0.5, stands(p.frame));
    if small {
        p.pos = in.emit_position + (p.pos - in.emit_position) * 0.1;
        p.vel *= 0.2;
        p.size *= 0.1;
        pull *= 0.12;
    }
    p.custom = vec4<f32>(p.size, pull, random(in.seed ^ 0x36u) - 0.5, 0.0);
    return p;
}

fn update(in: UpdateInput, p: FightPoint) -> FightPoint {
    var q = p;
    q.vel = drag(q.vel, 2.4, in.dt);
    q.vel.y -= params.gravity * p.custom.y * in.dt;
    q.size = q.custom.x * (1.0 - life01(q));
    if !stands(q.frame) { q.turn += q.custom.z * 8.0 * in.dt; }
    return q;
}
