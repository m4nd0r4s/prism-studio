//! The game without an OS window (I3b): what `PRISM_EMBED=1` means.
//!
//! In the Studio's Play the game is a separate process (a crash of it cannot take the Studio
//! down) but it has **no window at all**: no Dock icon, nothing off screen, nothing to close. The
//! Studio's Game tab is its screen.
//!
//! How it works, in Bevy 0.20.1, with the game adding nothing but [`crate::StudioLink`] after its
//! `DefaultPlugins`:
//!
//! * **No event loop.** The plugin replaces the runner winit set with a plain loop
//!   ([`runner`]) paced to the stream's frame rate, so winit never creates an OS window (it does
//!   that when its event loop runs) and macOS never makes the process an app.
//! * **A virtual window.** The game's `PrimaryWindow` entity stays: it is the game's view of its
//!   screen (`Window::width`, the cursor position, `WindowResized`, the scale factor, the camera
//!   projection, UI layout, picking) and the Studio is who resizes it (`prism.frame.subscribe`).
//!   [`sync`] sends the window messages winit would have sent (`WindowCreated`, `WindowResized`,
//!   `WindowScaleFactorChanged`) so Bevy's own camera system follows.
//! * **A swap chain that is an image.** There is no surface to draw on, so the window's
//!   [`ExtractedWindow`] (render world) gets the texture of an offscreen [`Image`] in the place
//!   of the swap chain texture ([`extract`], [`attach`]). Cameras keep their `Window` target, so
//!   everything that matches a camera with its window keeps working. The picture is read back
//!   from that image (`embed::capture`).
//!
//! An app without a window or without a renderer (a headless run) gets none of this: the plugin
//! leaves its runner alone and the Studio sees `prism.frame.subscribe` refused.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use bevy::app::{AppExit, PluginsState};
use bevy::camera::CameraUpdateSystems;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::camera::extract_cameras;
use bevy::render::render_asset::{RenderAssets, prepare_assets};
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::sync_world::RenderEntity;
use bevy::render::texture::GpuImage;
use bevy::render::view::prepare_view_attachments;
use bevy::render::view::window::{ExtractedWindow, prepare_windows};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};
use bevy::window::{
    PrimaryWindow, RawHandleWrapper, WindowCreated, WindowResized, WindowScaleFactorChanged,
};

/// The picture's format: what a macOS surface would be, so every pipeline specialises as for a
/// real window (`embed::write_frame` swizzles when the ring wants RGBA).
pub(crate) const FORMAT: TextureFormat = TextureFormat::Bgra8UnormSrgb;

/// The frame rate the loop is paced to (the stream's `fps`; 60 until the Studio says).
static TARGET_FPS: AtomicU32 = AtomicU32::new(60);

pub(crate) fn set_target_fps(fps: u32) {
    TARGET_FPS.store(fps.clamp(1, 240), Ordering::Relaxed);
}

/// The offscreen picture that stands in for the window's swap chain.
#[derive(Resource, Clone)]
pub(crate) struct VirtualSurface {
    pub image: Handle<Image>,
    /// What the last frame announced to Bevy: physical size and scale factor.
    seen: Option<(UVec2, f32)>,
}

fn target_image(size: UVec2) -> Image {
    let mut image = Image::new_target_texture(size.x.max(1), size.y.max(1), FORMAT, None);
    // uninitialised on the GPU (every frame is drawn over); readable for the stream
    image.data = None;
    // a resized target is drawn over, never copied from (Bevy warns when it has nothing to copy)
    image.copy_on_resize = false;
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    image
}

/// Makes the game windowless. Called by the plugin when `PRISM_EMBED` is set; returns `false`
/// (and changes nothing) for an app that has no primary window or no renderer.
pub(crate) fn install(app: &mut App) -> bool {
    if app.get_sub_app(RenderApp).is_none() || !app.world().contains_resource::<Assets<Image>>() {
        return false;
    }
    let world = app.world_mut();
    let size = {
        let mut q = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
        let Ok(mut window) = q.single_mut(world) else {
            return false;
        };
        window.focused = true;
        UVec2::new(
            window.resolution.physical_width(),
            window.resolution.physical_height(),
        )
    };
    let image = world
        .resource_mut::<Assets<Image>>()
        .add(target_image(size));
    app.insert_resource(VirtualSurface { image, seen: None });
    app.set_runner(runner);
    app.add_systems(PostUpdate, sync.before(CameraUpdateSystems));
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .add_systems(
                ExtractSchedule,
                (extract_handle, extract.before(extract_cameras)),
            )
            .add_systems(
                Render,
                attach
                    .in_set(RenderSystems::PrepareViews)
                    .after(prepare_windows)
                    .after(prepare_assets::<GpuImage>)
                    .before(prepare_view_attachments),
            )
            .add_systems(Render, crate::stream::stream.in_set(RenderSystems::Cleanup));
    }
    true
}

/// The loop: what `ScheduleRunnerPlugin` does, paced to the stream's rate, ended by `AppExit`.
///
/// The pace is kept with **absolute deadlines** (the next frame is due one period after the last
/// one was *due*, not after it ended) and the last milliseconds of a wait are spent spinning:
/// `thread::sleep` in a background-only process wakes 2 to 3 ms late (timer coalescing), which on
/// a 16.7 ms period made the loop run at 52 fps instead of 60 (I9, measured). The spin margin
/// follows the overshoot actually seen, so a machine whose sleep is exact spins almost nothing.
fn runner(mut app: App) -> AppExit {
    while app.plugins_state() == PluginsState::Adding {
        bevy::tasks::tick_global_task_pools_on_main_thread();
    }
    app.finish();
    app.cleanup();
    let mut due = Instant::now();
    let mut margin = Duration::from_micros(2500);
    loop {
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
        let period = Duration::from_secs_f64(1.0 / TARGET_FPS.load(Ordering::Relaxed) as f64);
        due += period;
        let now = Instant::now();
        if due <= now {
            // late: do not try to catch up with a burst of frames
            if now - due > period * 2 {
                due = now;
            }
            continue;
        }
        if let Some(coarse) = (due - now).checked_sub(margin) {
            let slept = Instant::now();
            std::thread::sleep(coarse);
            let over = slept.elapsed().saturating_sub(coarse);
            // the margin: the worst overshoot lately, decaying slowly
            margin = margin
                .mul_f32(0.98)
                .max(over + Duration::from_micros(300))
                .clamp(Duration::from_micros(300), Duration::from_millis(5));
        }
        while Instant::now() < due {
            std::hint::spin_loop();
        }
    }
}

/// Sends the window messages winit would send and keeps the offscreen picture the window's size.
fn sync(
    mut surface: ResMut<VirtualSurface>,
    mut images: ResMut<Assets<Image>>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut created: MessageWriter<WindowCreated>,
    mut resized: MessageWriter<WindowResized>,
    mut scaled: MessageWriter<WindowScaleFactorChanged>,
) {
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let size = UVec2::new(
        window.resolution.physical_width().max(1),
        window.resolution.physical_height().max(1),
    );
    let scale = window.resolution.scale_factor();
    let seen = surface.seen;
    if seen == Some((size, scale)) {
        return;
    }
    if seen.is_none_or(|(s, _)| s != size) {
        let _ = images.insert(surface.image.id(), target_image(size));
    }
    match seen {
        None => {
            created.write(WindowCreated { window: entity });
        }
        Some((old_size, old_scale)) => {
            if old_scale != scale {
                scaled.write(WindowScaleFactorChanged {
                    window: entity,
                    scale_factor: scale as f64,
                });
            }
            if old_size != size {
                resized.write(WindowResized {
                    window: entity,
                    width: window.resolution.width(),
                    height: window.resolution.height(),
                });
            }
        }
    }
    surface.seen = Some((size, scale));
}

/// Render world, `ExtractSchedule`: what `extract_windows` does for a window that has an OS
/// window, for the virtual one (it has no `RawHandleWrapper`, so that system skips it).
/// The windows without a native handle: the virtual ones.
type VirtualWindows = Query<
    'static,
    'static,
    (RenderEntity, &'static Window, Has<PrimaryWindow>),
    Without<RawHandleWrapper>,
>;

fn extract(
    mut commands: Commands,
    mut extracted: Query<&mut ExtractedWindow>,
    windows: Extract<VirtualWindows>,
) {
    for (render_entity, window, primary) in &windows {
        if !primary {
            continue;
        }
        commands.entity(render_entity).insert(PrimaryWindow);
        let (w, h) = (
            window.resolution.physical_width().max(1),
            window.resolution.physical_height().max(1),
        );
        match extracted.get_mut(render_entity) {
            Ok(mut e) => {
                e.size_changed = (w, h) != (e.physical_width, e.physical_height);
                e.physical_width = w;
                e.physical_height = h;
                e.present_mode_changed = false;
            }
            Err(_) => {
                commands.entity(render_entity).insert(ExtractedWindow {
                    physical_width: w,
                    physical_height: h,
                    present_mode: window.present_mode,
                    desired_maximum_frame_latency: window.desired_maximum_frame_latency,
                    swap_chain_texture_view: None,
                    swap_chain_texture: None,
                    swap_chain_texture_format: None,
                    swap_chain_texture_view_format: None,
                    size_changed: false,
                    present_mode_changed: false,
                    alpha_mode: window.composite_alpha_mode,
                    needs_initial_present: false,
                });
            }
        }
    }
}

/// Render world, `Render`: the offscreen picture's texture is the window's swap chain texture.
fn attach(
    mut windows: Query<&mut ExtractedWindow, Without<RawHandleWrapper>>,
    images: Res<RenderAssets<GpuImage>>,
    surface: Option<Res<RenderVirtualSurface>>,
) {
    let Some(surface) = surface else { return };
    let Some(gpu) = images.get(&surface.0) else {
        return;
    };
    for mut window in &mut windows {
        window.swap_chain_texture_view = Some(gpu.texture_view.clone());
        window.swap_chain_texture_format = Some(gpu.texture_descriptor.format);
        window.swap_chain_texture_view_format = Some(gpu.view_format());
    }
}

/// The offscreen picture's handle in the render world.
#[derive(Resource)]
pub(crate) struct RenderVirtualSurface(pub Handle<Image>);

/// Render world, `ExtractSchedule`: the handle crosses once.
fn extract_handle(
    mut commands: Commands,
    surface: Extract<Option<Res<VirtualSurface>>>,
    have: Option<Res<RenderVirtualSurface>>,
) {
    if have.is_none()
        && let Some(s) = surface.as_ref()
    {
        commands.insert_resource(RenderVirtualSurface(s.image.clone()));
    }
}
