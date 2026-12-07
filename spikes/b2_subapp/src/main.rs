//! Spike (b2): can the Edit World be a **second, complete Bevy `App`** (its own world, schedules,
//! asset server and *its own RenderApp*) inside the Studio process, sharing only the GPU device?
//!
//! * The Studio (main) app owns the window and the UI. It builds the edit `App` right after its own
//!   plugins are finished (so the `RenderDevice`, `RenderQueue`, adapter and `RenderInstance` exist)
//!   and stores it as a non-send resource; one system calls `edit.update()` per frame.
//! * The edit app is `DefaultPlugins` without a window or winit, with `RenderCreation::Manual`
//!   (the same device), no pipelined rendering. Its camera renders to an `Image`.
//! * The picture crosses the two renderers through the `GpuImage`: a system in the edit render world
//!   publishes the target's `GpuImage` (an `Arc` to the wgpu texture) and a system in the Studio's
//!   render world inserts it under the id of a placeholder `Image` that the UI node shows.
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::app::PluginsState;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::TextureFormat;
use bevy::render::renderer::{RenderAdapter, RenderAdapterInfo, RenderDevice, RenderInstance, RenderQueue};
use bevy::render::settings::{RenderCreation, RenderResources};
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderPlugin, RenderSystems, pipelined_rendering::PipelinedRenderingPlugin};
use bevy::window::{ExitCondition, WindowPosition, WindowResolution};
use bevy::winit::WinitPlugin;
use spike_common::SpikeRunPlugin;

const W: u32 = 640;
const H: u32 = 400;

/// The picture handed from the edit render world to the Studio render world.
#[derive(Resource, Clone, Default)]
struct Shared(Arc<Mutex<Option<GpuImage>>>);

/// The Studio's placeholder image (what the UI node shows) and the edit target's id in the edit app.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct DisplayId(AssetId<Image>);
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct EditTargetId(AssetId<Image>);

struct EditApp {
    app: App,
    updates: u32,
    ms: Vec<f32>,
}

#[derive(Component)]
struct Spinner;

fn main() -> AppExit {
    let shared = Shared::default();
    let mut studio = App::new();
    studio
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Prism Studio spike b2: the Edit World as a second App".into(),
                    resolution: WindowResolution::new(W, H).with_scale_factor_override(1.0),
                    position: WindowPosition::At(IVec2::new(60, 60)),
                    ..default()
                }),
                ..default()
            }).disable::<PipelinedRenderingPlugin>(),
            SpikeRunPlugin,
        ))
        .insert_resource(shared.clone())
        .add_systems(Startup, studio_setup)
        .add_systems(Update, tick_edit_world)
        .add_plugins(ExtractResourcePlugin::<DisplayId>::default());

    // Make the Studio's render world adopt the edit picture.
    studio
        .sub_app_mut(RenderApp)
        .insert_resource(shared.clone())
        .add_systems(Render, adopt_edit_image.in_set(RenderSystems::PrepareMeshes));

    // Finish the Studio's plugins now (the renderer exists after `finish`), take the device and
    // build the edit app on it. `run()` accepts an app that is already finished.
    while studio.plugins_state() == PluginsState::Adding {
        bevy::tasks::tick_global_task_pools_on_main_thread();
    }
    studio.finish();
    // Before `cleanup()`: pipelined rendering moves the RenderApp to its own thread there.
    let res = {
        let main = studio.world();
        let render = studio.sub_app(RenderApp).world();
        RenderResources(
            main.resource::<RenderDevice>().clone(),
            main.resource::<RenderQueue>().clone(),
            main.resource::<RenderAdapterInfo>().clone(),
            main.resource::<RenderAdapter>().clone(),
            render.resource::<RenderInstance>().clone(),
        )
    };
    studio.cleanup();
    let edit = build_edit_app(res, shared);
    studio.world_mut().insert_non_send(edit);
    studio.run()
}

fn build_edit_app(res: RenderResources, shared: Shared) -> EditApp {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, close_when_requested: false, ..default() })
            .set(RenderPlugin { render_creation: RenderCreation::Manual(Box::new(res)), ..default() })
            .disable::<WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>()
            .disable::<LogPlugin>(),
    )
    .add_plugins(ExtractResourcePlugin::<EditTargetId>::default())
    .add_systems(Startup, edit_setup)
    .add_systems(Update, spin);
    app.sub_app_mut(RenderApp)
        .insert_resource(shared)
        .add_systems(Render, publish_edit_image.in_set(RenderSystems::PrepareMeshes));
    while app.plugins_state() == PluginsState::Adding {
        bevy::tasks::tick_global_task_pools_on_main_thread();
    }
    app.finish();
    app.cleanup();
    EditApp { app, updates: 0, ms: vec![] }
}

fn edit_setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let target = images.add(Image::new_target_texture(W, H, TextureFormat::Rgba8UnormSrgb, None));
    commands.insert_resource(EditTargetId(target.id()));
    commands.spawn((
        Camera3d::default(),
        RenderTarget::Image(ImageRenderTarget { handle: target, scale_factor: 1.0 }),
        Msaa::Off,
        Transform::from_xyz(0.0, 2.0, 5.0).looking_at(Vec3::new(0.0, 0.5, 0.0), Vec3::Y),
        RenderLayers::default(),
    ));
    commands.spawn((DirectionalLight { illuminance: 9000.0, ..default() }, Transform::from_xyz(2.0, 5.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y)));
    commands.spawn((Mesh3d(meshes.add(Cuboid::new(8.0, 0.1, 8.0))), MeshMaterial3d(mats.add(Color::srgb(0.6, 0.6, 0.62)))));
    commands.spawn((Spinner, Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))), MeshMaterial3d(mats.add(Color::srgb(0.9, 0.35, 0.2))), Transform::from_xyz(0.0, 0.6, 0.0)));
}

fn spin(mut q: Query<&mut Transform, With<Spinner>>) {
    for mut t in &mut q {
        t.rotate_y(0.04);
    }
}

fn studio_setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // The placeholder: the same format and size as the edit target; the real texture replaces its
    // GpuImage in the Studio's render world every frame.
    let display = images.add(Image::new_target_texture(W, H, TextureFormat::Rgba8UnormSrgb, None));
    commands.insert_resource(DisplayId(display.id()));
    commands.spawn((Camera2d, IsDefaultUiCamera));
    commands.spawn((
        Node { width: Val::Px(W as f32), height: Val::Px(H as f32), ..default() },
        ImageNode::new(display),
    ));
}

/// Studio main world, exclusive: advances the edit app one frame.
fn tick_edit_world(world: &mut World) {
    let Some(mut edit) = world.remove_non_send::<EditApp>() else { return };
    let t = Instant::now();
    edit.app.update();
    let ms = t.elapsed().as_secs_f32() * 1000.0;
    edit.updates += 1;
    edit.ms.push(ms);
    if edit.updates == 200 {
        let n = edit.ms.len();
        let tail = &edit.ms[n - 100..];
        let mean = tail.iter().sum::<f32>() / 100.0;
        let max = tail.iter().cloned().fold(0.0, f32::max);
        println!("SPIKE_B2 edit app update(): mean {mean:.2} ms, max {max:.2} ms over 100 frames (includes its own render world)");
        let ids = edit.app.world().resource::<EditTargetId>().0;
        println!("SPIKE_B2 edit world entities: {}", edit.app.world().entities().count_spawned());
        let _ = ids;
    }
    world.insert_non_send(edit);
}

/// Edit render world: publish the target's `GpuImage`.
fn publish_edit_image(gpu_images: Res<RenderAssets<GpuImage>>, target: Option<Res<EditTargetId>>, shared: Res<Shared>) {
    if let Some(t) = target
        && let Some(gi) = gpu_images.get(t.0)
    {
        *shared.0.lock().unwrap() = Some(gi.clone());
    }
}

/// Studio render world: show the edit picture under the placeholder's id.
fn adopt_edit_image(mut gpu_images: ResMut<RenderAssets<GpuImage>>, shared: Res<Shared>, display: Option<Res<DisplayId>>) {
    let (Some(d), Some(img)) = (display, shared.0.lock().unwrap().clone()) else { return };
    gpu_images.insert(d.0, img);
}
