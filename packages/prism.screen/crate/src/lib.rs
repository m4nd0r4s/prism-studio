//! `prism.screen`: the picture settings a player expects. The Gobo host module `screen`:
//!
//! * `set_full(on)` / `is_full()`: the whole screen, without a border;
//! * `set_sharp(part)` / `sharp()`: how much of the window's pixels the 3D cameras draw (1: all). The picture is enlarged under
//!   the interface, which stays sharp;
//! * `set_limit(millions)` / `limit()`: no more pixels than so many, whatever the window has;
//! * `set_auto(rate)` / `is_auto()`: as sharp as the computer or phone can at so many pictures a second;
//! * `set_shadows(size)` / `shadows()`: the side of the sun's shadow map;
//! * `set_sync(on)` / `is_sync()`: wait for the screen;
//! * `rate()`: pictures a second; `pixels()`: what the 3D cameras draw now.
//!
//! Nothing is changed until a game calls a setter.
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::light::DirectionalLightShadowMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::ui::IsDefaultUiCamera;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode, WindowRef};
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};
use gobo::core::schema::Value;

mod auto;
pub use auto::Auto;

/// What the game asked for.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub full: Option<bool>,
    pub sync: Option<bool>,
    pub shadows: Option<usize>,
    pub sharp: f32,
    /// The most pixels the 3D cameras draw, whatever the window has (0: no limit).
    pub limit: f32,
    /// Chooses a part itself, so that the pictures come in time.
    pub auto: Auto,
    /// Pictures a second, smoothed.
    pub rate: f32,
}
impl Default for Screen {
    fn default() -> Self {
        Self { full: None, sync: None, shadows: None, sharp: 1.0, limit: 0.0, auto: Auto::default(), rate: 0.0 }
    }
}

impl Screen {
    /// The part of the width and of the height of this window that is drawn.
    pub fn part(&self, window: UVec2) -> f32 {
        let all = window.x as f32 * window.y as f32;
        let most = if self.limit > 0.0 && all > 0.0 { self.sharp.min((self.limit / all).sqrt()) } else { self.sharp };
        (most * self.auto.part()).max(most.min(0.25))
    }
}

/// How many pixels the cameras draw for a window of this size.
pub fn drawn(window: UVec2, sharp: f32) -> UVec2 {
    (window.as_vec2() * sharp.clamp(0.25, 1.0)).round().as_uvec2().max(UVec2::ONE)
}

/// The smaller picture, and what shows it in the window.
#[derive(Resource, Default)]
struct Small {
    image: Option<Handle<Image>>,
    size: UVec2,
    /// The camera of the interface, and the picture under it.
    shows: Option<(Entity, Entity)>,
    /// The 3D cameras that draw into it.
    cameras: Vec<Entity>,
}

fn window(screen: Res<Screen>, mut windows: Query<&mut Window, With<PrimaryWindow>>, map: Option<ResMut<DirectionalLightShadowMap>>) {
    if let Ok(mut w) = windows.single_mut() {
        if let Some(full) = screen.full
            && full != (w.mode != WindowMode::Windowed)
        {
            w.mode = if full { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
        }
        if let Some(sync) = screen.sync {
            let mode = if sync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync };
            if w.present_mode != mode {
                w.present_mode = mode;
            }
        }
    }
    if let (Some(size), Some(mut map)) = (screen.shadows, map)
        && map.size != size
    {
        map.size = size;
    }
}

fn rate(time: Res<Time<Real>>, mut screen: ResMut<Screen>, windows: Query<&Window, With<PrimaryWindow>>) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        screen.auto.frame(dt, windows.single().is_ok_and(|w| w.focused));
        let now = 1.0 / dt;
        screen.rate = if screen.rate <= 0.0 { now } else { screen.rate + (now - screen.rate) * (dt / 0.8).min(1.0) };
    }
}

#[allow(clippy::too_many_arguments)]
fn smaller(
    screen: Res<Screen>,
    mut small: ResMut<Small>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(Entity, &mut RenderTarget, &mut Projection), With<Camera3d>>,
) {
    let Ok(window) = windows.single() else { return };
    let full = window.physical_size();
    if full.min_element() < 1 {
        return; // a minimised window
    }
    let on_window = |t: &RenderTarget| matches!(t, RenderTarget::Window(WindowRef::Primary));
    let part = screen.part(full);
    if part > 0.995 {
        if let Some((camera, picture)) = small.shows.take() {
            for &e in &small.cameras {
                if let Ok((_, mut t, mut p)) = cameras.get_mut(e) {
                    *t = RenderTarget::Window(WindowRef::Primary);
                    // Bevy does not look at a target that changed: without this the camera, and the interface with its
                    // buttons, keep the size of the small picture
                    p.set_changed();
                }
            }
            commands.entity(camera).despawn();
            commands.entity(picture).despawn();
            *small = Small::default();
        }
        return;
    }
    let size = drawn(full, part);
    if small.shows.is_none() && !cameras.iter().any(|(_, t, _)| on_window(t)) {
        return; // no 3D camera in the window: none yet, or a film
    }
    let image = match &small.image {
        Some(h) if small.size == size => h.clone(),
        Some(h) => {
            if let Some(mut i) = images.get_mut(h) {
                i.resize(Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 });
            }
            h.clone()
        }
        None => images.add(Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None)),
    };
    let resized = small.size != size;
    small.size = size;
    small.image = Some(image.clone());
    // as many logical pixels as the window has: what a script measures on the picture stays right
    let factor = size.x as f32 / window.width().max(1.0);
    small.cameras.retain(|e| cameras.contains(*e));
    for (e, mut t, mut p) in &mut cameras {
        let ours = small.cameras.contains(&e);
        if on_window(&t) || (ours && resized) {
            *t = RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: factor });
            p.set_changed();
            if !ours {
                small.cameras.push(e);
            }
        }
    }
    if small.shows.is_none() {
        let camera = commands
            .spawn((
                Name::new("Screen: interface"),
                Camera2d,
                Camera { order: 1000, ..default() },
                Msaa::Off,
                IsDefaultUiCamera,
            ))
            .id();
        let picture = commands
            .spawn((
                Name::new("Screen: picture"),
                Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
                ImageNode { image, image_mode: NodeImageMode::Stretch, ..default() },
                GlobalZIndex(i32::MIN),
                UiTargetCamera(camera),
            ))
            .id();
        small.shows = Some((camera, picture));
    }
}

/// The `screen` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "screen", ctx = HostCtx)]
impl Api {
    /// The game on the whole screen, without a border, or in its window.
    pub fn set_full(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<Screen>().full = Some(on);
    }
    /// Is the game on the whole screen?
    pub fn is_full(ctx: &mut HostCtx) -> bool {
        let world = ctx.world();
        if let Some(on) = world.resource::<Screen>().full {
            return on;
        }
        world.query_filtered::<&Window, With<PrimaryWindow>>().iter(world).next().is_some_and(|w| w.mode != WindowMode::Windowed)
    }
    /// How much of the width and of the height of the window the 3D cameras draw, 0.25 to 1: less is faster and softer. The interface stays sharp.
    pub fn set_sharp(ctx: &mut HostCtx, part: f64) {
        ctx.world().resource_mut::<Screen>().sharp = (part as f32).clamp(0.25, 1.0);
    }
    pub fn sharp(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Screen>().sharp as f64
    }
    /// The most pixels the 3D cameras draw, in millions, whatever the size of the window (0: no limit). A picture that is 60 a second in a small window stays so on a screen with four times the pixels.
    pub fn set_limit(ctx: &mut HostCtx, millions: f64) {
        ctx.world().resource_mut::<Screen>().limit = (millions.max(0.0) * 1.0e6) as f32;
    }
    pub fn limit(ctx: &mut HostCtx) -> f64 {
        (ctx.world().resource::<Screen>().limit / 1.0e6) as f64
    }
    /// Keeps the game at so many pictures a second (30, 60; 0: off): the 3D cameras draw less when the pictures are late, and more again when there is time. `set_sharp` and `set_limit` stay the most it draws.
    pub fn set_auto(ctx: &mut HostCtx, rate: f64) {
        let mut s = ctx.world().resource_mut::<Screen>();
        let want = rate.clamp(0.0, 240.0) as f32;
        if s.auto.want != want {
            s.auto = Auto::new(want);
        }
    }
    pub fn is_auto(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Screen>().auto.want > 0.0
    }
    /// The side of the shadow map of the sun, in texels (512 to 8192; Bevy begins with 2048).
    pub fn set_shadows(ctx: &mut HostCtx, size: i64) {
        ctx.world().resource_mut::<Screen>().shadows = Some((size.clamp(512, 8192) as usize).next_power_of_two());
    }
    pub fn shadows(ctx: &mut HostCtx) -> i64 {
        let world = ctx.world();
        let asked = world.resource::<Screen>().shadows;
        asked.or(world.get_resource::<DirectionalLightShadowMap>().map(|m| m.size)).unwrap_or(2048) as i64
    }
    /// Wait for the screen before the next picture (no tearing), or draw as fast as it goes.
    pub fn set_sync(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<Screen>().sync = Some(on);
    }
    pub fn is_sync(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Screen>().sync.unwrap_or(true)
    }
    /// Has the player this window in front? (The system slows a hidden one down: its `rate` says nothing.)
    pub fn is_front(ctx: &mut HostCtx) -> bool {
        let world = ctx.world();
        world.query_filtered::<&Window, With<PrimaryWindow>>().iter(world).next().is_some_and(|w| w.focused)
    }
    /// Pictures a second, over the last second or so.
    pub fn rate(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Screen>().rate as f64
    }
    /// How many pixels the 3D cameras draw now: width and height.
    #[gobo(values, sig = "() -> Vec2")]
    pub fn pixels(ctx: &mut HostCtx) -> Value {
        let world = ctx.world();
        let full = world.query_filtered::<&Window, With<PrimaryWindow>>().iter(world).next().map_or(UVec2::ONE, |w| w.physical_size());
        let p = drawn(full, world.resource::<Screen>().part(full));
        Value::Vec(vec![p.x as f64, p.y as f64])
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.screen: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Screen>().init_resource::<Small>().init_resource::<Assets<Image>>();
        app.add_systems(Update, (rate, window, smaller).chain().after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `screen` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.screen (made by `cargo test` in crate/): the screen module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<Screen>().init_resource::<Small>().init_resource::<Assets<Image>>();
        app.init_resource::<DirectionalLightShadowMap>().add_systems(Update, (rate, window, smaller).chain());
        let w = app.world_mut().spawn((Window { resolution: (1000, 600).into(), ..default() }, PrimaryWindow)).id();
        let c = app.world_mut().spawn((Camera3d::default(), RenderTarget::default())).id();
        (app, w, c)
    }

    #[test]
    fn a_smaller_picture_and_back() {
        let (mut app, _, c) = app();
        app.update();
        assert!(matches!(app.world().get::<RenderTarget>(c), Some(RenderTarget::Window(_))));
        app.world_mut().resource_mut::<Screen>().sharp = 0.5;
        app.update();
        let Some(RenderTarget::Image(t)) = app.world().get::<RenderTarget>(c).cloned() else { panic!("the camera draws into an image") };
        let size = app.world().resource::<Assets<Image>>().get(&t.handle).unwrap().size();
        assert_eq!(size, UVec2::new(500, 300));
        assert!((size.x as f32 / t.scale_factor - 1000.0).abs() < 0.01, "as many logical pixels as the window");
        app.world_mut().resource_mut::<Screen>().sharp = 0.7;
        app.update();
        assert_eq!(app.world().resource::<Assets<Image>>().get(&t.handle).unwrap().size(), UVec2::new(700, 420));
        let looked = |app: &App| app.world().entity(c).get_ref::<Projection>().unwrap().last_changed();
        let before = looked(&app);
        app.world_mut().resource_mut::<Screen>().sharp = 1.0;
        app.update();
        assert!(matches!(app.world().get::<RenderTarget>(c), Some(RenderTarget::Window(_))));
        assert_ne!(looked(&app), before, "Bevy measures the window again only when the projection changes");
        assert_eq!(app.world_mut().query::<&UiTargetCamera>().iter(app.world()).count(), 0, "nothing is left behind");
    }

    #[test]
    fn a_limit_is_for_the_windows_that_are_larger() {
        let s = Screen { limit: 2.0e6, ..default() };
        assert_eq!(s.part(UVec2::new(1280, 720)), 1.0);
        let d = drawn(UVec2::new(3456, 2234), s.part(UVec2::new(3456, 2234)));
        assert!((d.x as f32 * d.y as f32 - 2.0e6).abs() < 5.0e3, "{d}");
        assert_eq!(Screen { sharp: 0.3, ..s }.part(UVec2::new(2000, 2000)), 0.3, "the smaller of the two");
    }

    #[test]
    fn a_film_is_left_alone() {
        let (mut app, _, c) = app();
        let film = app.world_mut().resource_mut::<Assets<Image>>().add(Image::new_target_texture(8, 8, TextureFormat::Rgba8UnormSrgb, None));
        app.world_mut().entity_mut(c).insert(RenderTarget::Image(film.clone().into()));
        app.world_mut().resource_mut::<Screen>().sharp = 0.5;
        app.update();
        assert_eq!(app.world().get::<RenderTarget>(c).unwrap().as_image(), Some(&film));
    }

    #[test]
    fn the_window_and_the_shadows_change_only_when_asked() {
        let (mut app, w, _) = app();
        app.update();
        assert_eq!(app.world().get::<Window>(w).unwrap().mode, WindowMode::Windowed);
        {
            let mut s = app.world_mut().resource_mut::<Screen>();
            (s.full, s.sync, s.shadows) = (Some(true), Some(false), Some(1024));
        }
        app.update();
        let window = app.world().get::<Window>(w).unwrap();
        assert!(matches!(window.mode, WindowMode::BorderlessFullscreen(_)) && window.present_mode == PresentMode::AutoNoVsync);
        assert_eq!(app.world().resource::<DirectionalLightShadowMap>().size, 1024);
    }
}
