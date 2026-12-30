//! The drawings of light: a ring, a wave, a sigil, rays on the ground, a dome round a body, a pillar standing up.
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::Fx;

/// The drawings of light are pixel art: small images painted in three tones (light, body, dark outline) and a dither order in the alpha,
/// tinted by the colour of the technique. They fade by dissolving in that order, the way the world's own dither works, never by smooth blending.
const SIZES: [usize; 3] = [64, 128, 256];

#[derive(Resource)]
pub(crate) struct MarkAssets {
    quad: Handle<Mesh>,
    dome: Handle<Mesh>,
    pillar: Handle<Mesh>,
    /// ground images by kind (0 ring, 1 wave, 2 sigil, 5 rays) and size
    ground: [[Handle<Image>; 3]; 6],
    /// a four by four dither, for what stands up
    stipple: Handle<Image>,
}

const BAYER: [[f32; 8]; 8] = [
    [0.0, 32.0, 8.0, 40.0, 2.0, 34.0, 10.0, 42.0],
    [48.0, 16.0, 56.0, 24.0, 50.0, 18.0, 58.0, 26.0],
    [12.0, 44.0, 4.0, 36.0, 14.0, 46.0, 6.0, 38.0],
    [60.0, 28.0, 52.0, 20.0, 62.0, 30.0, 54.0, 22.0],
    [3.0, 35.0, 11.0, 43.0, 1.0, 33.0, 9.0, 41.0],
    [51.0, 19.0, 59.0, 27.0, 49.0, 17.0, 57.0, 25.0],
    [15.0, 47.0, 7.0, 39.0, 13.0, 45.0, 5.0, 37.0],
    [63.0, 31.0, 55.0, 23.0, 61.0, 29.0, 53.0, 21.0],
];

const LIGHT: u8 = 255;
const BODY: u8 = 205;
const OUTLINE: u8 = 70;

/// How far a point is from a segment.
fn seg(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

/// A band of the given inner and outer radius (in pixels) at distance `d`: its tone, if any. One pixel of outline on each side, one of light on the inside.
fn band(d: f32, inner: f32, outer: f32) -> Option<u8> {
    if d < inner - 1.0 || d > outer + 1.0 {
        None
    } else if d < inner || d > outer {
        Some(OUTLINE)
    } else if d < inner + 1.0 {
        Some(LIGHT)
    } else {
        Some(BODY)
    }
}

fn paint(kind: usize, n: usize) -> Image {
    let mut data = vec![0u8; n * n * 4];
    let half = n as f32 / 2.0;
    let scale = n as f32 / 64.0;
    let star: Vec<Vec2> = (0..5).map(|k| Vec2::from_angle(std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / 5.0)).collect();
    for y in 0..n {
        for x in 0..n {
            let p = Vec2::new(x as f32 + 0.5 - half, y as f32 + 0.5 - half);
            let d = p.length();
            let u = d / half;
            let line = 1.0 * scale.sqrt();
            let tone = match kind {
                0 => band(d, half - 4.5 * line - 1.0, half - 1.0),
                1 => band(d, half - 2.5 * line - 1.0, half - 1.0),
                2 => {
                    // outer ring, inner ring, the star and a dash of rune between them
                    let mut t = band(d, half - 3.5 * line - 1.0, half - 1.0).or(band(d, half * 0.66, half * 0.66 + 2.0 * line));
                    let mut star_d = f32::MAX;
                    for k in 0..5 {
                        star_d = star_d.min(seg(p, star[k] * half * 0.93, star[(k + 2) % 5] * half * 0.93));
                    }
                    if star_d < 2.2 * line {
                        t = Some(OUTLINE);
                    }
                    if star_d < 1.2 * line {
                        t = Some(BODY);
                    }
                    if d > half * 0.7 && d < half * 0.9 {
                        let a = p.y.atan2(p.x) / std::f32::consts::TAU * 12.0;
                        if (a - a.round()).abs() < 0.12 && ((a.round() as i32) % 2 == 0) {
                            t = Some(LIGHT);
                        }
                    }
                    t
                }
                _ => {
                    // twelve wedges that thin out towards the tip, long and short in turn
                    let mut t = None;
                    for k in 0..12 {
                        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 12.0);
                        let long = if k % 2 == 0 { 0.97 } else { 0.68 };
                        let from = a * half * 0.2;
                        let to = a * half * long;
                        let along = ((p - from).dot(to - from) / (to - from).length_squared()).clamp(0.0, 1.0);
                        let width = (3.4 * (1.0 - along) + 0.4) * scale.sqrt();
                        let across = seg(p, from, to);
                        if across < width + 1.0 && u < long + 0.02 {
                            t = Some(if across < width * 0.45 { LIGHT } else if across < width { BODY } else { t.unwrap_or(OUTLINE) });
                        }
                    }
                    t
                }
            };
            if let Some(tone) = tone {
                let at = (y * n + x) * 4;
                // the alpha is the order in which the pixel appears and goes
                let order = (BAYER[y % 8][x % 8] + 1.0) / 64.0;
                data[at..at + 4].copy_from_slice(&[tone, tone, tone, (40.0 + order * 215.0) as u8]);
            }
        }
    }
    let mut image = Image::new(Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.sampler = ImageSampler::nearest();
    image
}

fn stipple() -> Image {
    let mut data = vec![0u8; 8 * 8 * 4];
    for y in 0..8 {
        for x in 0..8 {
            let order = (BAYER[y][x] + 1.0) / 64.0;
            let at = (y * 8 + x) * 4;
            data[at..at + 4].copy_from_slice(&[255, 255, 255, (40.0 + order * 215.0) as u8]);
        }
    }
    let mut image = Image::new(Extent3d { width: 8, height: 8, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::Repeat, mag_filter: ImageFilterMode::Nearest, min_filter: ImageFilterMode::Nearest, ..default() });
    image
}

pub(crate) fn mark_setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut images: ResMut<Assets<Image>>) {
    let quad = meshes.add(Plane3d::default().mesh().size(2.0, 2.0));
    let dome = meshes.add(Sphere::new(1.0).mesh().uv(28, 16));
    let pillar = meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(20));
    let mut ground: [[Handle<Image>; 3]; 6] = Default::default();
    for kind in [0usize, 1, 2, 5] {
        for (i, n) in SIZES.iter().enumerate() {
            ground[kind][i] = images.add(paint(kind, *n));
        }
    }
    commands.insert_resource(MarkAssets { quad, dome, pillar, ground, stipple: images.add(stipple()) });
}


#[derive(Component)]
pub(crate) struct MarkLight {
    kind: u32,
    age: f32,
    seconds: f32,
    radius: f32,
    material: Handle<StandardMaterial>,
    lamp: Entity,
}

/// The coloured light a drawing throws on the ground and on the bodies around it.
#[derive(Component)]
pub(crate) struct MarkLamp;

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn fade(t: f32) -> f32 {
    (t / 0.12).clamp(0.0, 1.0) * (1.0 - ((t - 0.6) / 0.4).clamp(0.0, 1.0))
}

pub(crate) fn marks(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<MarkAssets>>,
    mut fx: ResMut<Fx>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lights: Query<(Entity, &mut MarkLight, &mut Transform, &GlobalTransform)>,
    mut lamps: Query<(&mut Transform, &mut PointLight), (With<MarkLamp>, Without<MarkLight>)>,
) {
    let Some(assets) = assets else { return };
    for m in fx.marks.drain(..) {
        let radius = m.radius.max(0.1);
        let tint = Color::srgb(m.colour.x, m.colour.y, m.colour.z);
        let size = SIZES.iter().position(|n| (2.0 * radius / *n as f32) <= 0.045).unwrap_or(2);
        let (mesh, texture, uv) = match m.kind {
            3 => (assets.dome.clone(), assets.stipple.clone(), bevy::math::Affine2::from_scale(Vec2::new(14.0, 7.0))),
            4 => (assets.pillar.clone(), assets.stipple.clone(), bevy::math::Affine2::from_scale(Vec2::new(10.0, 6.0))),
            k => (assets.quad.clone(), assets.ground[k as usize][size].clone(), bevy::math::Affine2::IDENTITY),
        };
        let material = materials.add(StandardMaterial { base_color: tint, base_color_texture: Some(texture), uv_transform: uv, unlit: true, alpha_mode: AlphaMode::Mask(1.0), cull_mode: None, depth_bias: 6.0, ..default() });
        let lamp = commands.spawn((MarkLamp, Name::new("Mark lamp"), Transform::from_translation(m.at + Vec3::Y * 1.2), PointLight { color: tint, range: 3.0 + radius * 2.0, intensity: 0.0, ..default() })).id();
        let place = Transform::from_translation(m.at + Vec3::Y * 0.06).with_scale(Vec3::splat(radius));
        let mut spawn = commands.spawn((
            Name::new("Mark of light"),
            MarkLight { kind: m.kind, age: 0.0, seconds: m.seconds.max(0.1), radius, material: material.clone(), lamp },
            Mesh3d(mesh),
            MeshMaterial3d(material),
            bevy::light::NotShadowCaster,
            place,
        ));
        if let Some(body) = m.body {
            spawn.insert((ChildOf(body), Transform::from_translation(Vec3::Y * 0.06).with_scale(Vec3::splat(radius))));
        }
    }
    for (entity, mut mark, mut place, global) in &mut lights {
        mark.age += time.delta_secs();
        let t = mark.age / mark.seconds;
        if t >= 1.0 {
            commands.entity(entity).despawn();
            commands.entity(mark.lamp).despawn();
            continue;
        }
        let r = mark.radius;
        let present = fade(t);
        let scale = match mark.kind {
            0 => Vec3::splat(r * (0.8 + 0.2 * ease_out(t * 6.0))),
            1 => Vec3::splat(r * (0.15 + 0.85 * ease_out(t))),
            2 => {
                place.rotation = Quat::from_rotation_y(mark.age * 0.5);
                Vec3::splat(r)
            }
            3 => Vec3::new(r, r * 0.9, r),
            4 => {
                let h = (r * 5.0 * ease_out(t * 4.0)).max(0.1);
                place.translation.y = h * 0.5;
                Vec3::new(r * 0.5, h, r * 0.5)
            }
            _ => {
                place.rotation = Quat::from_rotation_y(mark.age * 0.8);
                Vec3::splat(r * (0.6 + 0.4 * ease_out(t * 4.0)))
            }
        };
        place.scale = scale;
        // a wave thins out as it spreads: it leaves by dissolving from the start
        let presence = if mark.kind == 1 { (1.0 - t).powf(1.2) } else { present };
        // the dome and the pillar are only sketched with dither; the drawings on the ground are full
        let most = if matches!(mark.kind, 3 | 4) { 0.4 } else { 1.0 };
        if let Some(mut material) = materials.get_mut(&mark.material) {
            material.alpha_mode = AlphaMode::Mask((1.0 - presence * most * 0.97).clamp(0.03, 1.0));
        }
        if let Ok((mut at, mut lamp)) = lamps.get_mut(mark.lamp) {
            at.translation = global.translation() + Vec3::Y * 1.2;
            lamp.intensity = 70_000.0 * r.clamp(1.0, 4.0) * presence;
        }
    }
}
