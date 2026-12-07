//! Spike (g): fidelity. The same scene (a graph material from a `.mat.ron`, a `.vfx.ron` effect, a
//! light and a floor) rendered
//!
//! * `--mode game`: as a game does: one camera, the window, default layers;
//! * `--mode edit`: as the Studio's Edit World does: everything on render layer 1, the camera
//!   rendering into an `Image` shown by a UI node, an overlay camera (layer 3) and an inactive pick
//!   camera (layer 2) in the same world, and the v0.8 shell open beside it
//!   (`STUDIO_G_MSAA=off` changes the camera on purpose, to show what a mismatch costs);
//! * `--mode compare`: runs both and compares the pictures with Prism's golden machinery
//!   (`prism_test::golden`, 0/255 and counts).
//!
//! Determinism: fixed 1/60 s steps, synchronous pipeline compilation, the effect is spawned only
//! once every asset is loaded and has a seed, and the capture happens a fixed number of frames
//! after the spawn.
use std::path::PathBuf;
use std::process::Command;

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{WindowPosition, WindowResolution};
use bevy_prism::inspector::shell::ShellLayout;
use bevy_prism::inspector::{InspectorUi, InspectorUiCommand, Panel};
use bevy_prism::particles::{ParticleCurve, ParticleGradient};
use bevy_prism::prelude::*;

const W: u32 = 960;
const H: u32 = 600;
const WARMUP: u32 = 120;

/// The module the demo effect names (`curve_sparks`), copied from Prism's `vfx_inspector` example.
#[derive(ParticleModule, Asset, TypePath, Clone, Default)]
#[particles(shader = "vfx/curve_sparks.wesl", capacity = 1024)]
pub struct CurveSparks {
    #[param(range = 0.5..=6.0)]
    pub rise: f32,
    #[param(range = -10.0..=10.0)]
    pub swirl: f32,
    #[param(range = 0.0..=1.5)]
    pub radius: f32,
    #[param(range = 0.5..=3.0)]
    pub life: f32,
    #[param(range = 0.05..=0.6)]
    pub base_size: f32,
    #[param]
    pub tint: LinearRgba,
    #[curve]
    pub size_over_life: ParticleCurve<f32>,
    #[gradient]
    pub color_over_life: ParticleGradient,
}

#[derive(Resource, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Game,
    Edit,
}

#[derive(Resource)]
struct Out(PathBuf);

#[derive(Resource)]
struct Handles {
    stone: Handle<DynamicSurfaceMaterial>,
    vfx: Handle<Vfx>,
    target: Option<Handle<Image>>,
    pick: Option<Handle<Image>>,
}

#[derive(Resource, Default)]
struct Phase {
    spawned_at: Option<u32>,
    frame: u32,
    shot: bool,
}

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.iter().position(|a| a == "--mode").and_then(|i| args.get(i + 1)).map_or("compare", String::as_str);
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    match mode {
        "compare" => compare(),
        "game" => run(Mode::Game, out.expect("--out")),
        "edit" => run(Mode::Edit, out.expect("--out")),
        m => panic!("unknown mode {m}"),
    }
}

fn run(mode: Mode, out: PathBuf) -> AppExit {
    App::new()
        .add_plugins((
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: format!("spike g: {}", if mode == Mode::Game { "game" } else { "edit world" }),
                        resolution: WindowResolution::new(W, H).with_scale_factor_override(1.0),
                        position: WindowPosition::At(IVec2::new(80, 80)),
                        ..default()
                    }),
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: RenderCreation::Automatic(Box::new(WgpuSettings::default())),
                    synchronous_pipeline_compilation: true,
                    ..default()
                }),
            PrismPlugins,
            DynamicSurfaceMaterialPlugin,
        ))
        .add_vfx_module_data::<CurveSparks>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(mode)
        .insert_resource(Out(out))
        .init_resource::<Phase>()
        .add_systems(Startup, setup)
        .add_systems(Update, (open_shell, step).chain())
        .run()
}

fn setup(
    mut commands: Commands,
    mode: Res<Mode>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    // The scene's layer: 1 (an editor layer of its own) or, with STUDIO_G_LAYERS=default, layer 0.
    let scene_layer = if std::env::var("STUDIO_G_LAYERS").as_deref() == Ok("default") { 0 } else { 1 };
    let layers = (*mode == Mode::Edit).then(|| RenderLayers::layer(scene_layer));
    let stone: Handle<DynamicSurfaceMaterial> = server.load("materials/moss_stone_mat.mat.ron");
    let vfx: Handle<Vfx> = server.load("vfx/inspector_demo.vfx.ron");
    let mut ent = |commands: &mut Commands, bundle: &mut dyn FnMut(&mut EntityCommands)| {
        let mut e = commands.spawn_empty();
        bundle(&mut e);
        if let Some(l) = &layers {
            e.insert(l.clone());
        }
    };
    ent(&mut commands, &mut |e| {
        e.insert((
            Mesh3d(meshes.add(Sphere::new(1.4).mesh().uv(96, 48))),
            DynamicMaterial3d(stone.clone()),
            Transform::from_xyz(-1.8, 1.4, 0.0),
        ));
    });
    ent(&mut commands, &mut |e| {
        e.insert((
            Mesh3d(meshes.add(Plane3d::default().mesh().size(14.0, 8.0))),
            MeshMaterial3d(standard.add(StandardMaterial { base_color: Color::srgb(0.32, 0.33, 0.36), perceptual_roughness: 0.9, ..default() })),
        ));
    });
    ent(&mut commands, &mut |e| {
        e.insert((
            DirectionalLight { illuminance: 18_000.0, color: Color::srgb(1.0, 0.92, 0.8), shadow_maps_enabled: true, ..default() },
            Transform::from_xyz(-4.0, 6.0, 3.0).looking_at(Vec3::new(0.0, 1.0, 0.0), Vec3::Y),
        ));
    });
    let cam_tf = Transform::from_xyz(0.0, 2.6, 7.5).looking_at(Vec3::new(0.0, 1.0, 0.0), Vec3::Y);
    let mut target = None;
    let mut pick = None;
    match *mode {
        Mode::Game => {
            // A game renders to its window; the window of this machine is clamped to a size we
            // do not control, so the game camera renders to an image of the same format and size.
            let mut t = Image::new_target_texture(W, H, TextureFormat::Rgba8UnormSrgb, None);
            t.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            let t = images.add(t);
            commands.spawn((Camera3d::default(), RenderTarget::Image(ImageRenderTarget { handle: t.clone(), scale_factor: 1.0 }), cam_tf));
            target = Some(t);
        }
        Mode::Edit => {
            let mut t = Image::new_target_texture(W, H, TextureFormat::Rgba8UnormSrgb, None);
            t.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            let t = images.add(t);
            let mut p = Image::new_target_texture(W, H, TextureFormat::Rgba8Unorm, None);
            p.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            let p = images.add(p);
            let mut cam = commands.spawn((
                Camera3d::default(),
                Camera { order: 0, ..default() },
                RenderTarget::Image(ImageRenderTarget { handle: t.clone(), scale_factor: 1.0 }),
                RenderLayers::layer(scene_layer),
                cam_tf,
            ));
            // Cameras that draw into one target must agree on `Msaa`: the overlay camera copies the scene
            // camera's setting (a mismatch gives a blank picture).
            let msaa = if std::env::var("STUDIO_G_MSAA").as_deref() == Ok("off") { Msaa::Off } else { Msaa::default() };
            cam.insert(msaa);
            cam.with_children(|c| {
                // The overlay camera (gizmos) and the pick camera, as in spike b.
                c.spawn((
                    Camera3d::default(),
                    Camera { order: 1, clear_color: ClearColorConfig::None, ..default() },
                    RenderTarget::Image(ImageRenderTarget { handle: t.clone(), scale_factor: 1.0 }),
                    RenderLayers::layer(3),
                    msaa,
                ));
                c.spawn((
                    Camera3d::default(),
                    Camera { order: -1, is_active: true, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
                    RenderTarget::Image(ImageRenderTarget { handle: p.clone(), scale_factor: 1.0 }),
                    RenderLayers::layer(2),
                    Msaa::Off,
                ));
            });
            // The UI: a UI camera and the viewport node; the shell opens on the right.
            commands.spawn((Camera2d, IsDefaultUiCamera));
            commands.spawn((Node { width: Val::Px(W as f32), height: Val::Px(H as f32), ..default() }, ImageNode::new(t.clone())));
            target = Some(t);
            pick = Some(p);
        }
    }
    commands.insert_resource(Handles { stone, vfx, target, pick });
}

fn open_shell(mut done: Local<bool>, mode: Res<Mode>, ui: Res<InspectorUi>, mut layout: ResMut<ShellLayout>, mut cmds: MessageWriter<InspectorUiCommand>) {
    if *done || *mode != Mode::Edit {
        return;
    }
    *done = true;
    layout.maximized = false;
    if !ui.open {
        cmds.write(InspectorUiCommand::Open(true));
    }
    cmds.write(InspectorUiCommand::Show(Panel::Materials));
}

fn step(
    mut commands: Commands,
    mode: Res<Mode>,
    h: Res<Handles>,
    out: Res<Out>,
    server: Res<AssetServer>,
    mut phase: ResMut<Phase>,
    mut exit: MessageWriter<AppExit>,
) {
    phase.frame += 1;
    if phase.spawned_at.is_none() {
        // Wait for every asset, then a few frames for the pipelines (they compile synchronously).
        let ready = server.is_loaded_with_dependencies(&h.stone) && server.is_loaded_with_dependencies(&h.vfx);
        if ready && phase.frame > 30 {
            let mut e = commands.spawn((VfxPlayer::new(h.vfx.clone()).with_seed(7), Transform::from_xyz(3.0, 0.0, 0.0)));
            if *mode == Mode::Edit {
                let l = if std::env::var("STUDIO_G_LAYERS").as_deref() == Ok("default") { 0 } else { 1 };
                e.insert(RenderLayers::layer(l));
            }
            phase.spawned_at = Some(phase.frame);
        }
        return;
    }
    let since = phase.frame - phase.spawned_at.unwrap();
    if since == WARMUP && !phase.shot {
        phase.shot = true;
        match (*mode, &h.target) {
            (_, Some(t)) => {
                commands.spawn(Screenshot::image(t.clone())).observe(save_to_disk(out.0.clone()));
                if let Some(p) = &h.pick {
                    // `save_to_disk` cannot write an `Rgba8Unorm` image: go through Prism's helper.
                    let path = out.0.with_extension("pick.png");
                    commands.spawn(Screenshot::image(p.clone())).observe(move |e: On<ScreenshotCaptured>| {
                        prism_test::golden::Rgba8Image::from_image(&e.image).save_png(&path).expect("pick png");
                    });
                }
            }
            _ => {}
        }
    }
    if since == WARMUP + 20 {
        exit.write(AppExit::Success);
    }
}

fn compare() -> AppExit {
    use prism_test::golden::{ImageDiff, Rgba8Image};
    let dir = std::env::temp_dir().join(format!("studio_g_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = std::env::current_exe().unwrap();
    let assets = std::env::var("BEVY_ASSET_ROOT")
        .unwrap_or_else(|_| "/Users/diogoleite/.t3/worktrees/prism/ux-v0.8-f911e74d80b4b5f5/crates/bevy_prism".into());
    let run = |mode: &str, file: &str, envs: &[(&str, &str)]| -> PathBuf {
        let path = dir.join(file);
        let mut c = Command::new(&exe);
        c.args(["--mode", mode, "--out", path.to_str().unwrap()]).env("BEVY_ASSET_ROOT", &assets).env_remove("STUDIO_G_MSAA").env_remove("STUDIO_G_LAYERS");
        for (k, v) in envs {
            c.env(k, v);
        }
        let st = c.output().expect("run");
        assert!(st.status.success(), "{mode} failed: {}", String::from_utf8_lossy(&st.stderr));
        path
    };
    let game_a = run("game", "game_a.png", &[]);
    let game_b = run("game", "game_b.png", &[]);
    let edit = run("edit", "edit.png", &[]);
    let edit_off = run("edit", "edit_msaa_off.png", &[("STUDIO_G_MSAA", "off")]);
    let edit0 = run("edit", "edit_layer0.png", &[("STUDIO_G_LAYERS", "default")]);
    let load = |p: &PathBuf| Rgba8Image::load_png(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let (ga, gb, e, eo, e0) = (load(&game_a), load(&game_b), load(&edit), load(&edit_off), load(&edit0));
    let report = |name: &str, a: &Rgba8Image, b: &Rgba8Image| {
        let d = ImageDiff::compute(a, b);
        println!("SPIKE_G {name}: {}x{} vs {}x{}: {} px differ by more than 0, {} by more than 8, {:.4}% over 8/255, max diff {}", a.width, a.height, b.width, b.height, d.over(0), d.over(8), d.fraction_over(8) * 100.0, d.max);
    };
    println!("SPIKE_G pictures in {}", dir.display());
    report("game run A vs game run B (is the setup deterministic?)", &ga, &gb);
    report("game vs Edit World, scene on render layer 1", &ga, &e);
    report("game vs Edit World, scene on the default layer 0", &ga, &e0);
    report("game vs Edit World (camera with Msaa::Off)", &ga, &eo);
    // The material's region only (the sphere and the floor on the left, no particles): exact?
    let region = |a: &Rgba8Image, b: &Rgba8Image| {
        let (mut n, mut max) = (0u32, 0u8);
        for y in 0..a.height {
            for x in 0..560.min(a.width) {
                let (p, q) = (a.pixel(x, y), b.pixel(x, y));
                let d = (0..4).map(|i| p[i].abs_diff(q[i])).max().unwrap_or(0);
                if d > 0 {
                    n += 1;
                    max = max.max(d);
                }
            }
        }
        (n, max)
    };
    println!("SPIKE_G material region (x < 560, no particles): game A vs game B {:?}, game vs Edit World (layer 0) {:?} (pixels differing, max diff)", region(&ga, &gb), region(&ga, &e0));
    // The pick image: is anything of the scene or the particles visible to the pick camera (layer 2)?
    let pick = load(&edit0.with_extension("pick.png"));
    let lit = (0..pick.height).flat_map(|y| (0..pick.width).map(move |x| (x, y))).filter(|&(x, y)| pick.pixel(x, y)[..3] != [0, 0, 0]).count();
    println!("SPIKE_G pick camera (layer 2, nothing pickable in this scene): {lit} non-black pixels (particles leak across layers if > 0)");
    // Keep the pictures for the docs.
    if let Some(keep) = std::env::var_os("STUDIO_G_KEEP") {
        let keep = PathBuf::from(keep);
        std::fs::create_dir_all(&keep).unwrap();
        for f in ["game_a.png", "edit.png", "edit_msaa_off.png", "edit_layer0.png"] {
            let _ = std::fs::copy(dir.join(f), keep.join(f));
        }
        let _ = std::fs::copy(dir.join("edit_layer0.pick.png"), keep.join("edit_layer0.pick.png"));
    }
    AppExit::Success
}
