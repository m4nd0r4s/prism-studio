//! The renderer of asset previews (session I5): the thumbnails of materials, prefabs, scenes,
//! models and UI documents, and the one large preview of the selected asset.
//!
//! ```text
//! Assets browser ──asks──▶ Previews.queue ──▶ stage 0..STAGES ──▶ image ──▶ .prism/thumbs/<key>.png
//!                                              │  own layer, own camera, own light, own image
//!                                              └─ spawn → wait for assets and bounds → frame the
//!                                                 camera → draw → read back → despawn
//! ```
//!
//! * **Never blocks.** A stage does one small step per frame (spawn, check readiness, arm the
//!   camera, read the result); the whole system stops starting work once a frame has used
//!   [`BUDGET_MS`]; readbacks are Bevy's asynchronous `Screenshot`. The picture is stored by a
//!   worker (`Make::Store`), so not even the PNG encoding runs here.
//! * **Own world slice.** Each stage draws on its own `RenderLayer` (from [`FIRST_LAYER`]) with its
//!   own camera and light, so the Edit World's viewport never sees it, and everything is
//!   `EditorOwned` (the world-ownership rule). The root sits far below the origin so the one frame
//!   a spawned model may spend on layer 0 is never in front of the viewport's camera.
//! * **Ready, then draw.** Assets load and pipelines compile over several frames: a stage waits
//!   until what it spawned is loaded and has bounds, draws, and if the picture is still empty
//!   (a pipeline was compiling) draws again, up to [`RETRIES`] times.
//! * **Framing.** A mesh-bearing preview (prefab, scene, model) frames the union of the bounds of
//!   what it spawned from a fixed three-quarter view; a material is a lit sphere.
//! * **Large preview.** One persistent stage ([`Large`]) draws the selection at a bigger size into
//!   an image the Assets details show; a drag over it orbits and the wheel zooms.

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use bevy::asset::{RenderAssetUsages, UntypedAssetId};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, PerspectiveProjection, Projection, RenderTarget};
use bevy::light::{AmbientLight, DirectionalLight, PointLight, SpotLight};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::ui::UiTargetCamera;
use bevy::window::RequestRedraw;
use bevy::world_serialization::WorldAssetRoot;
use bevy_prism::asset::{DynamicMaterial3d, DynamicSurfaceMaterial};
use prism_scene::resolve::{SceneLoader, resolve};
use prism_scene::spawn::{SpawnOptions, spawn_scene};
use prism_scene::{Scene, format};
use prism_studio_core::previews::{How, UI_W};
use prism_studio_core::thumbs::{self, SIZE, Thumb};

use crate::model::Studio;
use crate::ownership::{EditorAssets, EditorOwned};

/// The first render layer a stage uses (0 is the scene, 1 to 3 are the viewport's).
pub const FIRST_LAYER: usize = 8;
/// How many thumbnails are drawn at the same time.
pub const STAGES: usize = 3;
/// The layer of the large preview.
pub const LARGE_LAYER: usize = FIRST_LAYER + STAGES;
/// The side of the large preview's image, px.
pub const LARGE_SIDE: u32 = 288;
/// A frame stops starting work after this long, ms.
pub const BUDGET_MS: f32 = 3.0;
/// Frames a stage waits for its assets before it gives up.
const TIMEOUT: u32 = 600;
/// Times a stage draws again when the picture came out empty.
const RETRIES: u8 = 3;
/// How far below the origin a stage's root sits.
const BELOW: f32 = -3000.0;
/// The field of view of the preview cameras, radians.
const FOV: f32 = 0.6;
/// The direction the camera looks from (towards the subject), before it is normalised.
const VIEW: Vec3 = Vec3::new(0.62, 0.42, 0.9);

/// A thumbnail to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuJob {
    /// The cache key.
    pub key: String,
    /// The way.
    pub how: How,
    /// The asset to draw (a project asset path).
    pub render: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Spawned: waiting for the assets and the bounds.
    Wait,
    /// The camera draws this frame; the copy is asked for on the next.
    Armed,
    /// The copy is on its way.
    Reading,
    /// A large preview: ready and drawing every frame.
    Live,
}

/// One drawing in progress.
struct Active {
    job: GpuJob,
    large: bool,
    layer: usize,
    root: Entity,
    camera: Entity,
    light: Option<Entity>,
    target: Handle<Image>,
    phase: Phase,
    age: u32,
    stable: u32,
    last_count: (usize, usize),
    tries: u8,
    wait: u32,
    started: Instant,
    /// A UI document draws no meshes: ready after a few frames.
    ui: bool,
    center: Vec3,
    radius: f32,
}

/// The large preview's state: what is shown and how it is turned.
#[derive(Default)]
pub struct Large {
    /// What the details want drawn.
    pub want: Option<GpuJob>,
    /// What is on the stage now.
    pub shown: Option<GpuJob>,
    /// The image the details show.
    pub image: Option<Handle<Image>>,
    /// Radians around the vertical axis.
    pub yaw: f32,
    /// Radians above the horizon.
    pub pitch: f32,
    /// Distance scale: 1 is the framed distance.
    pub zoom: f32,
    /// The stage is ready and drawing.
    pub live: bool,
    /// Why it cannot be drawn.
    pub failed: Option<String>,
    /// Frames drawn since it went live (the check waits for one).
    pub frames: u32,
}

/// What the renderer measured, for the budget text and the checks.
#[derive(Default, Clone, Debug)]
pub struct PreviewStats {
    /// Thumbnails drawn.
    pub rendered: usize,
    /// Thumbnails that could not be drawn.
    pub failed: usize,
    /// Pictures that stayed empty after every retry (a locked screen draws nothing).
    pub blank: usize,
    /// Draws repeated because the picture was empty.
    pub retries: usize,
    /// The longest time the system spent in one frame, ms.
    pub frame_ms_max: f32,
    /// Frames the system did something in.
    pub frames: u32,
    /// Sum of the time it spent, ms.
    pub frame_ms_sum: f32,
    /// How long each thumbnail took from its spawn to its picture, ms.
    pub job_ms: Vec<f32>,
}

/// The renderer: a queue of thumbnails, the stages, the finished ones and the large preview.
#[derive(Resource, Default)]
pub struct Previews {
    queue: VecDeque<GpuJob>,
    queued: HashSet<String>,
    stages: [Option<Box<Active>>; STAGES],
    large_stage: Option<Box<Active>>,
    captured: Vec<(Entity, Image)>,
    /// Finished: the key and the picture or why there is none.
    pub done: Vec<(String, Result<Thumb, String>)>,
    /// What it measured.
    pub stats: PreviewStats,
    /// The large preview.
    pub large: Large,
    /// Nothing is drawn while this is set (the check pauses it to look at the queue).
    pub paused: bool,
}

impl Previews {
    /// Queues a thumbnail (a key asked for twice is drawn once).
    pub fn request(&mut self, job: GpuJob) {
        if self.queued.contains(&job.key) || self.is_on_stage(&job.key) {
            return;
        }
        self.queued.insert(job.key.clone());
        self.queue.push_back(job);
    }

    fn is_on_stage(&self, key: &str) -> bool {
        self.stages.iter().flatten().any(|a| a.job.key == key)
    }

    /// Drops queued work whose key is not in `wanted` (it scrolled out of view). What is being
    /// drawn finishes. Returns the dropped keys, so they can be asked for again.
    pub fn want(&mut self, wanted: &HashSet<String>) -> Vec<String> {
        let mut dropped = Vec::new();
        let Self { queue, queued, .. } = self;
        queue.retain(|j| {
            let keep = wanted.contains(&j.key);
            if !keep {
                dropped.push(j.key.clone());
            }
            keep
        });
        for k in &dropped {
            queued.remove(k);
        }
        dropped
    }

    /// Whether anything is queued or being drawn (not counting the large preview).
    pub fn busy(&self) -> bool {
        !self.queue.is_empty() || self.stages.iter().any(Option::is_some)
    }

    /// How many are waiting, and how many are on a stage.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.queue.len(),
            self.stages.iter().filter(|s| s.is_some()).count(),
        )
    }

    /// Asks for the large preview of `job` (`None`: none).
    pub fn show_large(&mut self, job: Option<GpuJob>) {
        self.large.want = job;
    }

    /// Turns the large preview by a drag of `delta` pixels.
    pub fn orbit(&mut self, delta: Vec2) {
        self.large.yaw -= delta.x * 0.01;
        self.large.pitch = (self.large.pitch + delta.y * 0.01).clamp(-1.4, 1.4);
    }

    /// Zooms the large preview by a wheel step.
    pub fn zoom(&mut self, step: f32) {
        self.large.zoom = (self.large.zoom * (1.0 - step * 0.1)).clamp(0.3, 4.0);
    }
}

/// Registers the renderer.
pub fn plugin(app: &mut App) {
    app.init_resource::<Previews>()
        .add_systems(Update, drive.after(crate::assets_ui::sync));
}

// ---- the system -----------------------------------------------------------------------------------

enum Step {
    Keep,
    Failed(String),
}

/// One frame of work: read what arrived, start what the budget allows, step every stage.
pub fn drive(world: &mut World) {
    let (idle, paused) = {
        let p = world.resource::<Previews>();
        (
            !p.busy()
                && p.large_stage.is_none()
                && p.large.want == p.large.shown
                && p.captured.is_empty(),
            p.paused,
        )
    };
    if idle || paused {
        return;
    }
    let t0 = Instant::now();
    world.resource_scope(|world: &mut World, mut p: Mut<Previews>| {
        // what the GPU copied last frame
        let captured = std::mem::take(&mut p.captured);
        for (stage, image) in captured {
            finish_capture(world, &mut p, stage, image);
        }
        // the large preview follows what the details want
        large_step(world, &mut p);
        // the thumbnails: start while the budget lasts, then step
        for i in 0..STAGES {
            if t0.elapsed().as_secs_f32() * 1000.0 > BUDGET_MS {
                break;
            }
            if p.stages[i].is_none() {
                let Some(job) = p.queue.pop_front() else {
                    continue;
                };
                p.queued.remove(&job.key);
                match begin(world, &job, i, false) {
                    Ok(a) => p.stages[i] = Some(Box::new(a)),
                    Err(why) => {
                        p.stats.failed += 1;
                        p.done.push((job.key, Err(why)));
                    }
                }
            }
        }
        for i in 0..STAGES {
            if t0.elapsed().as_secs_f32() * 1000.0 > BUDGET_MS {
                break;
            }
            let Some(mut a) = p.stages[i].take() else {
                continue;
            };
            match step(world, &mut a) {
                Step::Keep => p.stages[i] = Some(a),
                Step::Failed(why) => {
                    p.stats.failed += 1;
                    let key = a.job.key.clone();
                    clean(world, &a);
                    p.done.push((key, Err(why)));
                }
            }
        }
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        p.stats.frames += 1;
        p.stats.frame_ms_sum += ms;
        p.stats.frame_ms_max = p.stats.frame_ms_max.max(ms);
    });
    // the app draws only when something asks: keep asking while there is work
    world.write_message(RequestRedraw);
}

// ---- starting a stage -----------------------------------------------------------------------------

fn make_target(world: &mut World, w: u32, h: u32) -> Handle<Image> {
    let mut img = Image::new_target_texture(w, h, TextureFormat::Rgba8UnormSrgb, None);
    img.asset_usage = RenderAssetUsages::default();
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    world.resource_scope::<EditorAssets, _>(|world, mut editor| {
        let mut images = world.resource_mut::<Assets<Image>>();
        editor.add(&mut images, img)
    })
}

/// Reads a scene (a prefab, a level) from disk and resolves what it instances.
struct DiskLoader<'a>(&'a dyn Fn(&str) -> Option<std::path::PathBuf>);

impl SceneLoader for DiskLoader<'_> {
    fn load(&self, path: &str) -> Result<std::sync::Arc<Scene>, String> {
        let abs = (self.0)(path).ok_or_else(|| format!("{path} is not in the project"))?;
        let text = std::fs::read_to_string(&abs).map_err(|e| e.to_string())?;
        format::read(&text)
            .map(std::sync::Arc::new)
            .map_err(|e| e.to_string())
    }
}

fn asset_path(world: &World, path: &str) -> Option<std::path::PathBuf> {
    world
        .resource::<Studio>()
        .session
        .as_ref()
        .and_then(|s| s.asset_abs(path))
}

/// Spawns what the job draws, its camera and its light.
fn begin(world: &mut World, job: &GpuJob, stage: usize, large: bool) -> Result<Active, String> {
    let layer = if large {
        LARGE_LAYER
    } else {
        FIRST_LAYER + stage
    };
    let layers = RenderLayers::layer(layer);
    let ui = job.how == How::Ui;
    let (w, h) = if large {
        (LARGE_SIDE, LARGE_SIDE)
    } else if ui {
        (UI_W, UI_W * 9 / 16)
    } else {
        (SIZE, SIZE)
    };
    let below = BELOW - 500.0 * (layer as f32 - FIRST_LAYER as f32);
    // a UI stage is a UI root: a plain node, no transform, no layers of its own (the camera that
    // draws it is the stage's `UiTargetCamera`)
    let root = if ui {
        world.spawn((EditorOwned, Name::new("preview stage"))).id()
    } else {
        world
            .spawn((
                EditorOwned,
                Name::new("preview stage"),
                Transform::from_xyz(0.0, below, 0.0),
                Visibility::default(),
                layers.clone(),
            ))
            .id()
    };
    let built: Result<(), String> = match job.how {
        How::Material => {
            let server = world.resource::<AssetServer>().clone();
            let handle: Handle<DynamicSurfaceMaterial> = server.load(job.render.clone());
            let mesh = world.resource_scope::<EditorAssets, _>(|world, mut editor| {
                let mut meshes = world.resource_mut::<Assets<Mesh>>();
                editor.add(&mut meshes, Sphere::new(0.5).mesh().uv(48, 24))
            });
            world.spawn((
                EditorOwned,
                Name::new("preview sphere"),
                Mesh3d(mesh),
                DynamicMaterial3d(handle),
                Transform::default(),
                layers.clone(),
                ChildOf(root),
            ));
            Ok(())
        }
        How::Scene | How::Ui => {
            let abs = |p: &str| asset_path(world, p);
            let host = abs(&job.render)
                .ok_or_else(|| format!("{} is not in the project", job.render))
                .and_then(|a| std::fs::read_to_string(a).map_err(|e| e.to_string()))
                .and_then(|t| format::read(&t).map_err(|e| e.to_string()));
            match host {
                Err(e) => Err(e),
                Ok(host) => {
                    let resolved = resolve(&host, &DiskLoader(&abs));
                    if job.how == How::Scene {
                        spawn_scene(world, &resolved.scene, root, &SpawnOptions::default());
                        hide_ui_roots(world, root);
                    } else {
                        // the UI is drawn by a 2D camera of its own, styled like the canvas
                        spawn_ui(world, root, &resolved.scene);
                    }
                    Ok(())
                }
            }
        }
        How::Model => {
            let server = world.resource::<AssetServer>().clone();
            let scene =
                server.load(bevy::gltf::GltfAssetLabel::Scene(0).from_asset(job.render.clone()));
            world.entity_mut(root).insert(WorldAssetRoot(scene));
            Ok(())
        }
        _ => Err("this kind is not drawn".into()),
    };
    if let Err(e) = built {
        world.entity_mut(root).despawn();
        return Err(e);
    }
    if !ui {
        tag_layers(world, root, &layers);
    }
    let target = make_target(world, w, h);
    let rt = RenderTarget::Image(ImageRenderTarget {
        handle: target.clone(),
        // (a target scale factor other than 1 drew nothing at all: the UI is shrunk by a
        // transform on its root instead, see `spawn_ui`)
        scale_factor: 1.0,
    });
    let (camera, light) = if ui {
        let cam = world
            .spawn((
                EditorOwned,
                Name::new("preview ui camera"),
                Camera2d,
                Camera {
                    order: -20 - layer as isize,
                    is_active: false,
                    clear_color: ClearColorConfig::Custom(Color::srgb(0.07, 0.08, 0.1)),
                    ..default()
                },
                rt,
            ))
            .id();
        // the stage's root is a UI root of this camera
        world.entity_mut(root).insert(UiTargetCamera(cam));
        (cam, None)
    } else {
        let cam = world
            .spawn((
                EditorOwned,
                Name::new("preview camera"),
                Camera3d::default(),
                Camera {
                    order: -20 - layer as isize,
                    is_active: false,
                    clear_color: ClearColorConfig::Custom(Color::srgba(0.0, 0.0, 0.0, 0.0)),
                    ..default()
                },
                rt,
                Projection::Perspective(PerspectiveProjection {
                    fov: FOV,
                    ..default()
                }),
                layers.clone(),
                Msaa::Sample4,
                AmbientLight {
                    brightness: 350.0,
                    ..default()
                },
                Transform::from_xyz(0.0, below + 0.3, 2.0)
                    .looking_at(Vec3::new(0.0, below, 0.0), Vec3::Y),
            ))
            .id();
        let light = world
            .spawn((
                EditorOwned,
                Name::new("preview light"),
                DirectionalLight {
                    illuminance: 9000.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(2.0, below + 3.0, 3.0)
                    .looking_at(Vec3::new(0.0, below, 0.0), Vec3::Y),
                layers,
            ))
            .id();
        (cam, Some(light))
    };
    Ok(Active {
        job: job.clone(),
        large,
        layer,
        root,
        camera,
        light,
        target,
        phase: Phase::Wait,
        age: 0,
        stable: 0,
        last_count: (0, 0),
        tries: 0,
        wait: 0,
        started: Instant::now(),
        ui,
        center: Vec3::new(0.0, below, 0.0),
        radius: 0.5,
    })
}

/// Puts `layers` on every entity under `root` that has none of its own.
fn tag_layers(world: &mut World, root: Entity, layers: &RenderLayers) {
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        if let Some(k) = world.get::<Children>(e) {
            stack.extend(k.iter());
        }
        if world.get::<RenderLayers>(e).is_none() {
            world.entity_mut(e).insert(layers.clone());
        }
    }
}

/// A scene's UI roots would draw on the Studio's own window: hide them.
fn hide_ui_roots(world: &mut World, root: Entity) {
    for e in descendants(world, root) {
        if world.get::<Node>(e).is_some() {
            world.entity_mut(e).insert(Visibility::Hidden);
        }
    }
}

fn descendants(world: &World, root: Entity) -> Vec<Entity> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        if let Some(k) = world.get::<Children>(e) {
            stack.extend(k.iter());
        }
        if e != root {
            out.push(e);
        }
    }
    out
}

/// The UI document, with the project's style sheets, under a holder of `root`.
fn spawn_ui(world: &mut World, root: Entity, scene: &Scene) {
    use prism_scene::ui::{self, StyleSheet};
    let ui_scale = world
        .get_resource::<UiScale>()
        .map_or(1.0, |s| s.0)
        .max(0.01);
    use prism_studio_core::ui_edit;
    let all: Vec<String> = world
        .resource::<Studio>()
        .session
        .as_ref()
        .and_then(|s| {
            s.with_library(|l| {
                l.files()
                    .iter()
                    .filter(|(_, i)| i.kind == prism_studio_core::kind::kinds::STYLE)
                    .map(|(p, _)| p.clone())
                    .collect()
            })
        })
        .unwrap_or_default();
    let paths = ui_edit::sheet_paths(scene, &all);
    let sheets: Vec<StyleSheet> = paths
        .iter()
        .filter_map(|p| asset_path(world, p))
        .filter_map(|a| std::fs::read_to_string(a).ok())
        .filter_map(|t| StyleSheet::read(&t).ok())
        .collect();
    let refs: Vec<&StyleSheet> = sheets.iter().collect();
    let (mut styled, _problems) = ui_edit::styled(scene, &refs);
    let root_id = ui::root_of(&styled).map(|r| r.id.clone());
    for e in &mut styled.entities {
        if Some(&e.id) == root_id.as_ref() {
            crate::ui_editor::canvas::full_screen(e);
        }
    }
    // the stage's root is the UI root (a UI root is a node with no parent at all); its own
    // background is what the camera draws first
    world.entity_mut(root).insert((
        BackgroundColor(Color::srgb(0.07, 0.08, 0.1)),
        // laid out as a 1280x720 screen and shrunk around its centre onto the picture
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px((UI_W as f32 - 1280.0 * ui_scale) / 2.0),
            top: Val::Px((UI_W as f32 * 9.0 / 16.0 - 720.0 * ui_scale) / 2.0),
            width: Val::Px(1280.0),
            height: Val::Px(720.0),
            ..default()
        },
        UiTransform::from_scale(Vec2::splat(UI_W as f32 / 1280.0 / ui_scale)),
    ));
    spawn_scene(world, &styled, root, &SpawnOptions::default());
}

// ---- stepping --------------------------------------------------------------------------------------

/// The union of the bounds of what is under `root`, in world space: `(centre, radius, meshes,
/// meshes that have bounds)`.
fn bounds(world: &World, root: Entity) -> (Vec3, f32, usize, usize) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let (mut meshes, mut bounded) = (0, 0);
    for e in descendants(world, root) {
        if world.get::<Mesh3d>(e).is_none() {
            continue;
        }
        meshes += 1;
        let (Some(aabb), Some(gt)) = (world.get::<Aabb>(e), world.get::<GlobalTransform>(e)) else {
            continue;
        };
        bounded += 1;
        let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for i in 0..8 {
            let corner = c + h * Vec3::new(
                if i & 1 == 0 { -1.0 } else { 1.0 },
                if i & 2 == 0 { -1.0 } else { 1.0 },
                if i & 4 == 0 { -1.0 } else { 1.0 },
            );
            let p = gt.affine().transform_point3(corner);
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    if bounded == 0 {
        return (Vec3::ZERO, 0.0, meshes, 0);
    }
    (
        (lo + hi) * 0.5,
        ((hi - lo) * 0.5).length().max(1e-3),
        meshes,
        bounded,
    )
}

fn has_light(world: &World, root: Entity) -> bool {
    descendants(world, root).into_iter().any(|e| {
        world.get::<DirectionalLight>(e).is_some()
            || world.get::<PointLight>(e).is_some()
            || world.get::<SpotLight>(e).is_some()
    })
}

/// The camera's place for a subject of `a.radius` at `a.center`, seen from the angles.
fn place_camera(world: &mut World, a: &Active, yaw: f32, pitch: f32, zoom: f32) {
    let dist = a.radius / (FOV / 2.0).sin() * 1.12 * zoom;
    let base = VIEW.normalize();
    // the orbit is relative to the three-quarter view
    let (y, p) = (
        base.x.atan2(base.z) + yaw,
        (base.y.asin() + pitch).clamp(-1.5, 1.5),
    );
    let dir = Vec3::new(y.sin() * p.cos(), p.sin(), y.cos() * p.cos());
    if let Some(mut t) = world.get_mut::<Transform>(a.camera) {
        *t = Transform::from_translation(a.center + dir * dist).looking_at(a.center, Vec3::Y);
    }
    if let Some(mut p) = world.get_mut::<Projection>(a.camera)
        && let Projection::Perspective(pp) = &mut *p
    {
        pp.near = (dist - a.radius * 1.5).max(a.radius * 0.02).max(0.001);
        pp.far = dist + a.radius * 4.0;
    }
    if let Some(l) = a.light
        && let Some(mut t) = world.get_mut::<Transform>(l)
    {
        // the light stays a little to the side of the camera, so every view is lit
        let side = Quat::from_rotation_y(0.6) * dir;
        *t = Transform::from_translation(a.center + side * dist + Vec3::Y * a.radius)
            .looking_at(a.center, Vec3::Y);
    }
}

fn set_camera(world: &mut World, cam: Entity, on: bool) {
    if let Some(mut c) = world.get_mut::<Camera>(cam)
        && c.is_active != on
    {
        c.is_active = on;
    }
}

fn step(world: &mut World, a: &mut Active) -> Step {
    a.age += 1;
    match a.phase {
        Phase::Wait => {
            if a.age > TIMEOUT {
                return Step::Failed(format!("timed out: {} did not load", a.job.render));
            }
            if a.ui {
                // layout and fonts need a few frames
                if a.age >= 6 {
                    set_camera(world, a.camera, true);
                }
                // (a retry waits again, longer each time: the UI pipelines compile on first use)
                if a.age >= 8 + 40 * a.tries as u32 {
                    a.phase = if a.large { Phase::Live } else { Phase::Armed };
                    a.wait = a.age;
                }
                return Step::Keep;
            }
            if let Some(why) = load_failed(world, a.root) {
                return Step::Failed(why);
            }
            let layers = RenderLayers::layer(a.layer);
            tag_layers(world, a.root, &layers);
            // a model's scene arrives some frames after its file loads
            let (center, radius, meshes, bounded) = bounds(world, a.root);
            let loaded = loaded_all(world, a.root);
            if meshes == 0 {
                // nothing yet; a scene or material with no mesh at all will not get one
                if (a.age > 90 && a.job.how != How::Model) || a.age > TIMEOUT / 2 {
                    return Step::Failed("nothing to draw".into());
                }
                return Step::Keep;
            }
            if bounded < meshes || !loaded {
                a.stable = 0;
                return Step::Keep;
            }
            if (meshes, bounded) == a.last_count {
                a.stable += 1;
            } else {
                a.stable = 0;
                a.last_count = (meshes, bounded);
            }
            if a.stable < 3 {
                return Step::Keep;
            }
            a.center = center;
            a.radius = radius.max(0.05);
            if a.job.how != How::Material
                && has_light(world, a.root)
                && let Some(l) = a.light.take()
            {
                // the scene brings its own lights
                world.entity_mut(l).despawn();
            }
            place_camera(world, a, 0.0, 0.0, 1.0);
            set_camera(world, a.camera, true);
            a.phase = if a.large { Phase::Live } else { Phase::Armed };
            a.wait = a.age;
            Step::Keep
        }
        Phase::Armed => {
            // the camera drew last frame: ask for the copy; it stays on while the copy is made
            let cam = a.camera;
            world.spawn(Screenshot::image(a.target.clone())).observe(
                move |e: On<ScreenshotCaptured>, mut p: ResMut<Previews>| {
                    p.captured.push((cam, e.image.clone()));
                },
            );
            a.phase = Phase::Reading;
            a.wait = a.age;
            Step::Keep
        }
        Phase::Reading => {
            if a.age - a.wait > 240 {
                return Step::Failed("the picture never arrived".into());
            }
            Step::Keep
        }
        Phase::Live => Step::Keep,
    }
}

/// What the stage spawned that has to load: a material or a model.
fn asset_ids(world: &World, root: Entity) -> Vec<UntypedAssetId> {
    let mut ids: Vec<UntypedAssetId> = Vec::new();
    if let Some(WorldAssetRoot(h)) = world.get::<WorldAssetRoot>(root) {
        ids.push(h.id().untyped());
    }
    for e in std::iter::once(root).chain(descendants(world, root)) {
        if let Some(m) = world.get::<DynamicMaterial3d>(e) {
            ids.push(m.0.id().untyped());
        }
    }
    ids
}

/// Everything the stage spawned that has a material or a model is loaded.
fn loaded_all(world: &World, root: Entity) -> bool {
    let server = world.resource::<AssetServer>();
    asset_ids(world, root)
        .into_iter()
        .all(|id| server.is_loaded_with_dependencies(id))
}

/// One of them failed to load (a typed material, a broken file): drawing it is pointless.
fn load_failed(world: &World, root: Entity) -> Option<String> {
    let server = world.resource::<AssetServer>();
    asset_ids(world, root)
        .into_iter()
        .find_map(|id| match server.get_load_state(id) {
            Some(bevy::asset::LoadState::Failed(e)) => Some(format!("it did not load: {e}")),
            _ => None,
        })
}

/// Takes the copy a stage asked for: empty means draw again, else the picture is done.
fn finish_capture(world: &mut World, p: &mut Previews, cam: Entity, image: Image) {
    let Some(i) = (0..STAGES).find(|i| p.stages[*i].as_ref().is_some_and(|a| a.camera == cam))
    else {
        return;
    };
    let mut a = p.stages[i].take().expect("a stage");
    let Some(data) = image.data.as_ref() else {
        p.stages[i] = Some(a);
        return;
    };
    let (w, h) = (image.width(), image.height());
    // how much of the picture was drawn (a transparent ground is alpha 0); a UI fills it all, so
    // there it is the difference from the clear colour that tells
    let first = [data[0], data[1], data[2]];
    let drawn = data
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 8 && (!a.ui || px[..3] != first))
        .count();
    let fraction = drawn as f32 / (w * h).max(1) as f32;
    // a UI is mostly its ground: a few words are a few pixels
    let least = if a.ui { 0.0005 } else { 0.01 };
    if fraction < least && a.tries < RETRIES {
        // a pipeline was still compiling: draw again after a few frames
        a.tries += 1;
        p.stats.retries += 1;
        a.phase = if a.ui { Phase::Wait } else { Phase::Armed };
        p.stages[i] = Some(a);
        return;
    }
    if fraction < least {
        // still empty after the retries: not a picture worth keeping (nor caching)
        p.stats.blank += 1;
        let key = a.job.key.clone();
        clean(world, &a);
        p.done.push((key, Err("nothing was drawn".into())));
        return;
    }
    let thumb = Thumb {
        width: w,
        height: h,
        rgba: std::sync::Arc::new(data.clone()),
    };
    p.stats
        .job_ms
        .push(a.started.elapsed().as_secs_f32() * 1000.0);
    p.stats.rendered += 1;
    let key = a.job.key.clone();
    clean(world, &a);
    p.done.push((key, Ok(thumb)));
}

/// Takes a stage out of the world.
fn clean(world: &mut World, a: &Active) {
    for e in [Some(a.root), Some(a.camera), a.light]
        .into_iter()
        .flatten()
    {
        if let Ok(em) = world.get_entity_mut(e) {
            em.despawn();
        }
    }
}

// ---- the large preview ----------------------------------------------------------------------------

fn large_step(world: &mut World, p: &mut Previews) {
    // a change of what is wanted takes the old stage out
    let want = p.large.want.clone();
    if p.large.shown != want {
        if let Some(a) = p.large_stage.take() {
            clean(world, &a);
        }
        p.large.shown = None;
        p.large.live = false;
        p.large.failed = None;
        p.large.frames = 0;
        if let Some(job) = &want {
            match begin(world, job, 0, true) {
                Ok(a) => {
                    p.large.image = Some(a.target.clone());
                    p.large.yaw = 0.0;
                    p.large.pitch = 0.0;
                    p.large.zoom = 1.0;
                    p.large_stage = Some(Box::new(a));
                }
                Err(why) => p.large.failed = Some(why),
            }
            p.large.shown = want.clone();
        }
    }
    let Some(mut a) = p.large_stage.take() else {
        return;
    };
    match step(world, &mut a) {
        Step::Failed(why) => {
            p.large.failed = Some(why);
            clean(world, &a);
            p.large.live = false;
        }
        Step::Keep => {
            if a.phase == Phase::Live {
                p.large.live = true;
                if !a.ui {
                    place_camera(world, &a, p.large.yaw, p.large.pitch, p.large.zoom);
                }
                p.large.frames += 1;
            }
            p.large_stage = Some(a);
        }
    }
}

/// What the check and the budget text read.
pub mod probe {
    use super::*;

    /// How many thumbnails the renderer drew.
    pub fn rendered(world: &World) -> usize {
        world.resource::<Previews>().stats.rendered
    }

    /// Whether the stage of the large preview is drawing.
    pub fn large_live(world: &World) -> bool {
        world.resource::<Previews>().large.live
    }

    /// Files in the cache directory.
    pub fn cached_files(world: &World) -> usize {
        world
            .resource::<Studio>()
            .session
            .as_ref()
            .map(|s| {
                std::fs::read_dir(s.thumbs_dir())
                    .map(|d| d.filter_map(|e| e.ok()).count())
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }

    /// The cache directory has a file for `key`.
    pub fn is_cached(world: &World, key: &str) -> bool {
        world
            .resource::<Studio>()
            .session
            .as_ref()
            .is_some_and(|s| {
                thumbs::cache_path(&s.thumbs_dir(), key).is_file()
                    || thumbs::card_path(&s.thumbs_dir(), key).is_file()
            })
    }
}
