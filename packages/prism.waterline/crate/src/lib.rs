//! `prism.waterline`: a lake or a river seen from the side, in pixel art, with what is under the water. It adds
//!
//! * [`Waterline`], the place: its painted masks, its palette of the hours ([`hours::HourPalette`], `.hours.ron`), the hour, mist, rain,
//!   wind and current. Give it to one entity; the package draws the whole picture (480 by 270 art pixels) on it;
//! * the Gobo host module `lake`: the hour and the weather, a pixel canvas to draw sprites, swimmers and lines on each frame, rings on
//!   the water, lights, and where the pointer is in art pixels.
//!
//! The origin of every position a script gives is the top left corner, y goes down, as in a drawing program.
pub mod canvas;
pub mod hours;

use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};
use bevy_prism::prelude::*;
use canvas::{Art, Canvas, H, W};
use hours::{COLORS, HourPalette, HourPaletteLoader, hex};
use std::collections::HashMap;

/// How much of the way of the view the land behind the water goes, and the land far away.
const MID: f32 = 0.55;
const FAR: f32 = 0.18;

/// A place by the water. The masks are PNGs 270 high and 480 wide or wider (a wide place is seen through a view that moves, `lake::set_view`): red is the light from the left, green the material times 12, blue the
/// light from the right, alpha what is there.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Transform, Visibility)]
pub struct Waterline {
    /// The land behind the water, and the bed under it.
    pub back: String,
    /// The land far away, behind `back`; it can be left out. In a wide place it goes by slower.
    pub far: String,
    /// What is near the eye: it is not in the mirror.
    pub front: String,
    /// The `.hours.ron`.
    pub palette: String,
    /// 0 to 24.
    pub hour: f32,
    /// Mist over the water, 0 none, 1 a thick one.
    pub mist: f32,
    /// 0 to 1.
    pub rain: f32,
    /// How much what is near the eye moves.
    pub wind: f32,
    /// The current, -1 (to the left) to 1 (to the right).
    pub flow: f32,
    /// Where the water begins at the far shore, in pixels from the top.
    pub horizon: f32,
    /// Where the water is cut, in pixels from the top.
    pub surface: f32,
    /// Where the moon stands.
    pub moon: Vec2,
}

impl Default for Waterline {
    fn default() -> Self {
        Self {
            back: String::new(),
            far: String::new(),
            front: String::new(),
            palette: String::new(),
            hour: 6.3,
            mist: 0.55,
            rain: 0.0,
            wind: 1.0,
            flow: 0.0,
            horizon: 141.0,
            surface: 196.0,
            moon: Vec2::new(236.0, 40.0),
        }
    }
}

#[derive(SurfaceMaterial2d, Asset, TypePath, Clone)]
#[material2d(shader = "packages/prism_waterline/waterline.wesl", name = "waterline")]
pub struct WaterlineMaterial {
    /// `xy` the sun, `z` the day, `w` the night.
    #[param]
    sun: Vec4,
    /// `xy` the moon, `z` mist, `w` rain.
    #[param]
    moon: Vec4,
    /// Horizon, surface, keel, time.
    #[param]
    water: Vec4,
    /// Wind, current, fade.
    #[param]
    air: Vec4,
    /// The left edge of the view: of the place, of the land behind, of the land far away.
    #[param]
    view: Vec4,
    /// `xy`, radius, strength.
    #[param]
    glow0: Vec4,
    #[param]
    glow1: Vec4,
    #[param]
    glow2: Vec4,
    #[param]
    glow3: Vec4,
    /// `xy`, age in seconds, strength.
    #[param]
    ripple0: Vec4,
    #[param]
    ripple1: Vec4,
    #[param]
    ripple2: Vec4,
    #[param]
    ripple3: Vec4,
    #[param]
    ripple4: Vec4,
    #[param]
    ripple5: Vec4,
    #[texture]
    back: Handle<Image>,
    #[texture]
    far: Handle<Image>,
    #[texture]
    front: Handle<Image>,
    #[texture]
    canvas: Handle<Image>,
    #[texture]
    palette: Handle<Image>,
}

const RIPPLES: usize = 6;
const GLOWS: usize = 4;
/// A ring is gone after so many seconds.
const RIPPLE_LIFE: f32 = 2.8;

/// What scripts drew and threw in the water.
#[derive(Resource)]
pub struct Stage {
    canvas: Canvas,
    /// The view from the next frame on, so that every script of a frame draws against the same one.
    next: i32,
    ripples: [Vec4; RIPPLES],
    glows: Vec<Vec4>,
    keel: f32,
    fade: f32,
    time: f32,
    art: HashMap<String, Handle<Image>>,
    told: std::collections::HashSet<String>,
}
impl Default for Stage {
    fn default() -> Self {
        Self { canvas: Canvas::default(), next: 0, ripples: [Vec4::ZERO; RIPPLES], glows: vec![], keel: H as f32 * 2.0, fade: 0.0, time: 20.0, art: HashMap::new(), told: default() }
    }
}

/// Where the surface is at `x`, in pixels from the top (the same wave the shader draws).
pub fn surface_at(x: f32, surface: f32, t: f32, ripples: &[Vec4]) -> f32 {
    let mut y = 0.8 * (x * 0.045 + t * 0.8).sin() + 0.5 * (x * 0.11 - t * 1.1).sin();
    for r in ripples.iter().filter(|r| r.w > 0.0) {
        let d = (x - r.x).abs() - r.z * 30.0;
        y += r.w * (-r.z * 1.5).exp() * (d * 0.5).sin() * (-d * d / 100.0).exp() * 3.0;
    }
    surface + (0.5 + y).floor()
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sun (`xy`, day, night) and mist of an hour.
pub fn sun_at(hour: f32, horizon: f32) -> (Vec4, f32) {
    let h = hour.rem_euclid(24.0);
    let way = (h - 5.2) / 13.9;
    let day = smooth(4.8, 6.2, h) * (1.0 - smooth(18.5, 19.9, h));
    let night = 1.0 - smooth(4.4, 5.9, h) * (1.0 - smooth(18.9, 20.6, h));
    let y = horizon - 15.0 - (std::f32::consts::PI * way.clamp(-0.1, 1.1)).sin() * (horizon - 33.0);
    (Vec4::new(96.0 + 208.0 * way, y, day, night), 0.75 * (-((h - 6.3) / 1.7).powi(2)).exp() + 0.15 * (1.0 - day))
}

#[derive(Component)]
struct Drawn {
    material: Handle<WaterlineMaterial>,
    hours: Handle<HourPalette>,
    from: [String; 4],
}

fn raw(assets: &AssetServer, path: &str) -> Handle<Image> {
    if path.is_empty() {
        return Handle::default();
    }
    assets
        .load_builder()
        .with_settings(|s: &mut ImageLoaderSettings| {
            s.is_srgb = false;
            s.sampler = ImageSampler::nearest();
        })
        .load(path.to_string())
}

fn plain(w: u32, h: u32) -> Image {
    let size = Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    let mut i = Image::new_fill(size, TextureDimension::D2, &[0, 0, 0, 0], TextureFormat::Rgba8Unorm, default());
    i.sampler = ImageSampler::nearest();
    i
}

#[allow(clippy::type_complexity)]
fn open(
    mut commands: Commands,
    places: Query<(Entity, &Waterline, Option<&Drawn>), Changed<Waterline>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WaterlineMaterial>>,
) {
    for (e, w, drawn) in &places {
        let from = [w.back.clone(), w.far.clone(), w.front.clone(), w.palette.clone()];
        if drawn.is_some_and(|d| d.from == from) {
            continue;
        }
        let z = Vec4::ZERO;
        let (canvas, palette) = match drawn.and_then(|d| materials.get(&d.material)) {
            Some(m) => (m.canvas.clone(), m.palette.clone()),
            None => (images.add(plain(W as u32, H as u32)), images.add(plain(COLORS as u32, 1))),
        };
        let material = materials.add(WaterlineMaterial {
            sun: z, moon: z, water: z, air: z, view: z, glow0: z, glow1: z, glow2: z, glow3: z,
            ripple0: z, ripple1: z, ripple2: z, ripple3: z, ripple4: z, ripple5: z,
            back: raw(&assets, &w.back),
            far: raw(&assets, &w.far),
            front: raw(&assets, &w.front),
            canvas,
            palette,
        });
        let hours = assets.load(w.palette.clone());
        commands.entity(e).try_insert((Mesh2d(meshes.add(Rectangle::new(W as f32, H as f32))), MeshMaterial2d(material.clone()), Drawn { material, hours, from }));
    }
}

/// Before the scripts of the frame: an empty canvas, older rings.
fn begin(mut stage: ResMut<Stage>, time: Res<Time>) {
    let dt = time.delta_secs();
    stage.canvas.clear();
    stage.canvas.view = stage.next;
    stage.glows.clear();
    stage.keel = H as f32 * 2.0;
    stage.time += dt;
    for r in &mut stage.ripples {
        r.z += dt;
        if r.z > RIPPLE_LIFE {
            *r = Vec4::ZERO;
        }
    }
}

fn paint(
    stage: Res<Stage>,
    places: Query<(&Waterline, &Drawn)>,
    hours: Res<Assets<HourPalette>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WaterlineMaterial>>,
) {
    for (w, d) in &places {
        let Some(mut m) = materials.get_mut(&d.material) else { continue };
        let (sun, morning) = sun_at(w.hour, w.horizon);
        m.sun = sun;
        m.moon = w.moon.extend(w.mist + morning * w.mist.min(1.0) * 1.4).extend(w.rain.clamp(0.0, 1.0));
        m.water = Vec4::new(w.horizon, w.surface, stage.keel, stage.time);
        m.air = Vec4::new(w.wind, w.flow, stage.fade, 0.0);
        let view = stage.canvas.view as f32;
        m.view = Vec4::new(view, (view * MID).round(), (view * FAR).round(), 0.0);
        // what was given in pixels of the place, in pixels of the picture
        let seen = |v: Vec4| Vec4::new(v.x - view, v.y, v.z, v.w);
        let g = |i: usize| stage.glows.get(i).copied().map_or(Vec4::ZERO, seen);
        (m.glow0, m.glow1, m.glow2, m.glow3) = (g(0), g(1), g(2), g(3));
        let r = stage.ripples.map(seen);
        (m.ripple0, m.ripple1, m.ripple2, m.ripple3, m.ripple4, m.ripple5) = (r[0], r[1], r[2], r[3], r[4], r[5]);
        if let Some(mut image) = images.get_mut(&m.canvas) {
            image.data = Some(stage.canvas.data.clone());
        }
        if let (Some(p), Some(mut image)) = (hours.get(&d.hours), images.get_mut(&m.palette)) {
            image.data = Some(p.at(w.hour).iter().flat_map(|c| [c[0], c[1], c[2], 1.0].map(|v| (v * 255.0).round() as u8)).collect());
        }
    }
}

fn place<R: Default>(ctx: &mut HostCtx, f: impl FnOnce(&mut Waterline) -> R) -> R {
    let world = ctx.world();
    let Some(e) = world.query_filtered::<Entity, With<Waterline>>().iter(world).next() else { return R::default() };
    world.get_mut::<Waterline>(e).map(|mut w| f(&mut w)).unwrap_or_default()
}

/// Runs with the picture at `path`, once it is loaded.
fn with_art(ctx: &mut HostCtx, path: &str, f: impl FnOnce(&mut Canvas, Art)) {
    let world = ctx.world();
    if !world.contains_resource::<Assets<Image>>() {
        return;
    }
    world.resource_scope(|world, mut stage: Mut<Stage>| {
        let handle = match stage.art.get(path) {
            Some(h) => h.clone(),
            None => {
                let h: Handle<Image> = world.resource::<AssetServer>().load(path.to_string());
                stage.art.insert(path.to_string(), h.clone());
                h
            }
        };
        let images = world.resource::<Assets<Image>>();
        let Some(image) = images.get(&handle) else { return };
        let (w, h) = (image.width() as i32, image.height() as i32);
        match image.data.as_deref() {
            Some(data) if data.len() == (w * h * 4) as usize => f(&mut stage.canvas, Art { data, w, h }),
            _ => {
                if stage.told.insert(path.to_string()) {
                    warn!("prism.waterline: `{path}` is not a picture of four bytes a pixel");
                }
            }
        }
    });
}

fn stage<R: Default>(ctx: &mut HostCtx, f: impl FnOnce(&mut Stage) -> R) -> R {
    ctx.world().get_resource_mut::<Stage>().map(|mut s| f(&mut s)).unwrap_or_default()
}

fn colour(text: &str) -> [f32; 3] {
    hex(text).unwrap_or([1.0, 0.0, 1.0])
}

/// The pointer in art pixels.
fn pointer(ctx: &mut HostCtx) -> Option<Vec2> {
    let world = ctx.world();
    let at = world.query_filtered::<&Window, With<PrimaryWindow>>().iter(world).next()?.cursor_position()?;
    let place = world.query_filtered::<&GlobalTransform, With<Waterline>>().iter(world).next()?.translation().truncate();
    let (camera, eye) = world.query_filtered::<(&Camera, &GlobalTransform), With<Camera2d>>().iter(world).find(|(c, _)| c.is_active)?;
    let p = camera.viewport_to_world_2d(eye, at).ok()? - place;
    let view = world.get_resource::<Stage>().map_or(0, |s| s.canvas.view) as f32;
    Some(Vec2::new(p.x + W as f32 / 2.0 + view, H as f32 / 2.0 - p.y))
}

/// The `lake` module: what scripts can call. Positions are art pixels from the top left corner.
pub struct Api;
#[gobo::module(name = "lake", ctx = HostCtx)]
impl Api {
    /// The hour of the place, 0 to 24.
    pub fn hour(ctx: &mut HostCtx) -> f64 {
        place(ctx, |w| w.hour as f64)
    }
    pub fn set_hour(ctx: &mut HostCtx, hour: f64) {
        place(ctx, |w| w.hour = (hour as f32).rem_euclid(24.0));
    }
    /// 0 in full day, 1 in full night.
    pub fn night(ctx: &mut HostCtx) -> f64 {
        place(ctx, |w| sun_at(w.hour, w.horizon).0.w as f64)
    }
    /// Another place: its two masks and its palette (paths from the asset root). The hour stays.
    pub fn set_place(ctx: &mut HostCtx, back: String, front: String, palette: String) {
        place(ctx, |w| (w.back, w.front, w.palette) = (back, front, palette));
    }
    /// The land far away of this place, a third mask ("": none).
    pub fn set_far(ctx: &mut HostCtx, far: String) {
        place(ctx, |w| w.far = far);
    }
    /// Which part of a wide place is seen: the column of the place at the left edge of the picture, from the next frame on. Everything
    /// that is drawn, asked and lit is in pixels of the place. The land behind the water goes by slower, and the land far away slower still.
    pub fn set_view(ctx: &mut HostCtx, x: f64) {
        stage(ctx, |s| s.next = x.round().max(0.0) as i32);
    }
    pub fn view(ctx: &mut HostCtx) -> f64 {
        stage(ctx, |s| s.canvas.view as f64)
    }
    /// Mist over the water, 0 to 1.
    pub fn set_mist(ctx: &mut HostCtx, mist: f64) {
        place(ctx, |w| w.mist = mist as f32);
    }
    /// Rain, 0 to 1.
    pub fn set_rain(ctx: &mut HostCtx, rain: f64) {
        place(ctx, |w| w.rain = rain as f32);
    }
    /// How much what is near the eye moves (1 a breeze).
    pub fn set_wind(ctx: &mut HostCtx, wind: f64) {
        place(ctx, |w| w.wind = wind as f32);
    }
    /// The current: -1 to the left, 1 to the right.
    pub fn set_flow(ctx: &mut HostCtx, flow: f64) {
        place(ctx, |w| w.flow = flow as f32);
    }
    /// Darkens the picture in bands, 0 to 1: a night that goes by, another place.
    pub fn set_fade(ctx: &mut HostCtx, fade: f64) {
        stage(ctx, |s| s.fade = fade.clamp(0.0, 1.0) as f32);
    }
    /// Where the surface is at `x` now.
    pub fn surface(ctx: &mut HostCtx, x: f64) -> f64 {
        let level = place(ctx, |w| w.surface);
        stage(ctx, |s| surface_at(x as f32, level, s.time, &s.ripples) as f64)
    }
    /// The mirror: what is drawn above `y` shows again under it, upside down, this frame.
    pub fn set_keel(ctx: &mut HostCtx, y: f64) {
        stage(ctx, |s| s.keel = y.round() as f32);
    }
    /// A ring on the water, and a wave at the cut. `strength` about 0.3 for a drop, 1 for a big fish.
    pub fn ripple(ctx: &mut HostCtx, x: f64, y: f64, strength: f64) {
        stage(ctx, |s| {
            // the oldest one makes room
            let i = (0..RIPPLES).max_by(|a, b| {
                let age = |i: usize| if s.ripples[i].w <= 0.0 { f32::MAX } else { s.ripples[i].z };
                age(*a).total_cmp(&age(*b))
            });
            s.ripples[i.unwrap_or(0)] = Vec4::new(x as f32, y as f32, 0.0, strength as f32);
        });
    }
    /// A light this frame (four at most): a lamp, a lure that shines.
    pub fn glow(ctx: &mut HostCtx, x: f64, y: f64, radius: f64, strength: f64) {
        stage(ctx, |s| {
            // one that does not reach the picture takes nobody's place
            let seen = x as f32 - s.canvas.view as f32;
            if s.glows.len() < GLOWS && seen > -radius as f32 && seen < W as f32 + radius as f32 {
                s.glows.push(Vec4::new(x as f32, y as f32, radius as f32, strength as f32));
            }
        });
    }
    /// Draws a picture this frame with its top left corner at `x`, `y`.
    pub fn sprite(ctx: &mut HostCtx, path: String, x: f64, y: f64, flip: bool) {
        with_art(ctx, &path, |c, a| c.sprite(a, 0, 1, x.round() as i32, y.round() as i32, flip));
    }
    /// The same with one frame of a strip of `frames`.
    pub fn frame(ctx: &mut HostCtx, path: String, frame: i64, frames: i64, x: f64, y: f64, flip: bool) {
        with_art(ctx, &path, |c, a| c.sprite(a, frame as i32, frames as i32, x.round() as i32, y.round() as i32, flip));
    }
    /// A swimmer this frame: the picture looks to the left and is bent in a wave toward its tail. `x`, `y` is its middle; `phase` moves the
    /// wave, `bend` is how far the tail goes (pixels), `tilt` lifts the head (-1 to 1); `shadow` above 0 draws only a dark shape, that strong.
    #[allow(clippy::too_many_arguments)]
    pub fn swim(ctx: &mut HostCtx, path: String, x: f64, y: f64, right: bool, scale: f64, phase: f64, bend: f64, tilt: f64, shadow: f64) {
        with_art(ctx, &path, |c, a| c.swim(a, x as f32, y as f32, right, scale as f32, phase as f32, bend as f32, tilt as f32, shadow as f32));
    }
    /// A thin line this frame, as `"f4e2c4"` and how strong; it hangs by `sag`. A grey one takes the colour of the light.
    #[allow(clippy::too_many_arguments)]
    pub fn line(ctx: &mut HostCtx, x0: f64, y0: f64, x1: f64, y1: f64, sag: f64, color: String, alpha: f64, dash: i64) {
        stage(ctx, |s| s.canvas.line(Vec2::new(x0 as f32, y0 as f32), Vec2::new(x1 as f32, y1 as f32), sag as f32, colour(&color), alpha as f32, dash as i32, false));
    }
    /// A stick this frame: a line with a body, lit like a sprite and seen in the mirror.
    pub fn stick(ctx: &mut HostCtx, x0: f64, y0: f64, x1: f64, y1: f64, sag: f64, color: String) {
        stage(ctx, |s| s.canvas.line(Vec2::new(x0 as f32, y0 as f32), Vec2::new(x1 as f32, y1 as f32), sag as f32, colour(&color), 1.0, 0, true));
    }
    /// A filled box this frame (alpha 1: a body).
    pub fn rect(ctx: &mut HostCtx, x: f64, y: f64, w: i64, h: i64, color: String, alpha: f64) {
        stage(ctx, |s| s.canvas.rect(x.round() as i32, y.round() as i32, w as i32, h as i32, colour(&color), alpha as f32));
    }
    /// Where the pointer is; -1 when it is not over the window.
    pub fn pointer_x(ctx: &mut HostCtx) -> f64 {
        pointer(ctx).map_or(-1.0, |p| p.x as f64)
    }
    pub fn pointer_y(ctx: &mut HostCtx) -> f64 {
        pointer(ctx).map_or(-1.0, |p| p.y as f64)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.waterline: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.register_type::<Waterline>().init_resource::<Stage>();
        app.add_systems(Update, begin.before(ScriptSet::Update));
        // a headless app (tests, tools) has no renderer
        if app.is_plugin_added::<bevy::sprite_render::SpriteRenderPlugin>() {
            app.add_surface_material_2d::<WaterlineMaterial>();
            app.init_asset::<HourPalette>().init_asset_loader::<HourPaletteLoader>();
            app.add_systems(PostUpdate, (open, paint).chain());
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of `lake` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.waterline (made by `cargo test` in crate/): the lake module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_goes_over_and_the_night_comes() {
        let noon = sun_at(12.0, 141.0).0;
        let dawn = sun_at(6.3, 141.0).0;
        assert!(noon.y < dawn.y && noon.x > dawn.x);
        assert_eq!((noon.z, noon.w), (1.0, 0.0));
        assert_eq!((sun_at(23.0, 141.0).0.z, sun_at(2.0, 141.0).0.w), (0.0, 1.0));
        assert!(sun_at(6.3, 141.0).1 > sun_at(12.0, 141.0).1, "more mist in the morning");
    }

    #[test]
    fn a_ring_moves_the_surface_and_then_it_is_still_again() {
        let calm = surface_at(100.0, 196.0, 3.0, &[]);
        let moved = (0..30).any(|i| (surface_at(100.0 + i as f32, 196.0, 3.0, &[Vec4::new(100.0, 196.0, 0.3, 1.5)]) - surface_at(100.0 + i as f32, 196.0, 3.0, &[])).abs() >= 1.0);
        assert!(moved);
        assert_eq!(surface_at(100.0, 196.0, 3.0, &[Vec4::new(300.0, 196.0, 0.1, 1.0)]), calm);
    }
}
