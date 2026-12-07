//! Spike (b): the Edit World. A scene rendered to an `Image` by its own camera, shown in a UI
//! node (the viewport panel), with an **ID-buffer pick** pass and a **translate gizmo** whose
//! interaction is plain math over the pointer (so it is testable by driving pointer events).
//!
//! Layers: 1 = the scene, 2 = pick proxies (one unlit colour per entity id), 3 = overlay (gizmo).
//! Cameras: edit (layer 1) and overlay (layer 3) draw into the colour image; the pick camera
//! (layer 2) draws into an `Rgba8Unorm` image that is read back on a click.
//!
//! Environment: `STUDIO_B_ENTITIES=<n>` spawns n extra cubes (stress), `STUDIO_B_SCRIPT=0` turns
//! the scripted check off (interactive: click to select, drag a gizmo arrow to move).
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::{PresentMode, WindowPosition, WindowResolution};
use bevy_prism::inspector::shell::ShellLayout;
use bevy_prism::inspector::{InspectorUi, InspectorUiCommand, Panel};
use bevy_prism::prelude::*;
use spike_common::SpikeRunPlugin;

fn dims() -> (u32, u32) {
    std::env::var("STUDIO_B_SIZE")
        .ok()
        .and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().unwrap_or(1024), b.parse().unwrap_or(640))))
        .unwrap_or((1024, 640))
}
const SCENE: usize = 1;
const PICK: usize = 2;
const OVERLAY: usize = 3;

#[derive(GizmoConfigGroup, Default, Reflect)]
struct EditGizmos;

#[derive(Component)]
struct Pickable(u32);
#[derive(Component)]
struct Selected;
#[derive(Component)]
struct EditCamera;
#[derive(Component)]
struct Viewport;
#[derive(Component)]
struct PickCamera;

#[derive(Resource)]
struct Targets {
    color: Handle<Image>,
    pick: Handle<Image>,
}

/// What the viewport panel's pointer observers (and the test script) feed.
#[derive(Message, Clone, Copy, Debug)]
enum ViewportPointer {
    Press(Vec2),
    Drag(Vec2),
    Release,
}

#[derive(Resource, Default)]
struct Drag {
    axis: Option<Vec3>,
    start_t: f32,
    start_translation: Vec3,
    entity: Option<Entity>,
}

#[derive(Resource, Default)]
struct PickState {
    pending: Option<(Vec2, Instant, u32)>,
    armed: Option<Vec2>,
    last: Option<Option<u32>>,
    last_latency_ms: f32,
    last_latency_frames: u32,
    frame: u32,
}

fn target_image(format: TextureFormat) -> Image {
    let mut img = Image::new_target_texture(dims().0, dims().1, format, None);
    img.asset_usage = RenderAssetUsages::default();
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    img
}

fn main() -> AppExit {
    let n_extra: u32 = std::env::var("STUDIO_B_ENTITIES").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Prism Studio spike b: the Edit World".into(),
                resolution: WindowResolution::new(dims().0 + 520, dims().1 + 24).with_scale_factor_override(1.0),
                position: WindowPosition::At(IVec2::new(60, 60)),
                present_mode: if n_extra > 0 { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync },
                ..default()
            }),
            ..default()
        }),
        PrismPlugins,
        SpikeRunPlugin,
    ))
    .insert_resource(if std::env::var("STUDIO_B_IDLE").is_ok() { bevy::winit::WinitSettings::desktop_app() } else { bevy::winit::WinitSettings::game() })
    .init_gizmo_group::<EditGizmos>()
    .add_message::<ViewportPointer>()
    .init_resource::<Drag>()
    .init_resource::<PickState>()
    .insert_resource(Extra(n_extra))
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (open_shell, script, handle_pointer, draw_gizmo, stream, idle_probe).chain(),
    );
    app.run()
}

#[derive(Resource)]
struct Extra(u32);

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut gizmo_cfgs: ResMut<GizmoConfigStore>,
    extra: Res<Extra>,
) {
    let color = images.add(target_image(TextureFormat::Rgba8UnormSrgb));
    let pick = images.add(target_image(TextureFormat::Rgba8Unorm));
    commands.insert_resource(Targets { color: color.clone(), pick: pick.clone() });
    gizmo_cfgs.config_mut::<EditGizmos>().0.render_layers = RenderLayers::layer(OVERLAY);

    // The window: one UI camera and the viewport panel (an image node).
    commands.spawn((Camera2d, IsDefaultUiCamera));
    commands
        .spawn((
            Viewport,
            Node { width: Val::Px(dims().0 as f32), height: Val::Px(dims().1 as f32), ..default() },
            ImageNode::new(color.clone()),
        ))
        .observe(|e: On<PointerPress>, mut w: MessageWriter<ViewportPointer>, q: Query<(&ComputedNode, &UiGlobalTransform), With<Viewport>>| {
            if let Some(p) = local(&q, e.pointer.position) { w.write(ViewportPointer::Press(p)); }
        })
        .observe(|e: On<PointerDrag>, mut w: MessageWriter<ViewportPointer>, q: Query<(&ComputedNode, &UiGlobalTransform), With<Viewport>>| {
            if let Some(p) = local(&q, e.pointer.position) { w.write(ViewportPointer::Drag(p)); }
        })
        .observe(|_: On<PointerRelease>, mut w: MessageWriter<ViewportPointer>| { w.write(ViewportPointer::Release); });

    // The edit camera and its two companions (same transform: they are children).
    let eye = Transform::from_xyz(0.0, 3.0, 8.0).looking_at(Vec3::new(0.0, 0.6, 0.0), Vec3::Y);
    commands
        .spawn((
            EditCamera,
            Camera3d::default(),
            Camera { order: 0, ..default() },
            RenderTarget::Image(ImageRenderTarget { handle: color.clone(), scale_factor: 1.0 }),
            RenderLayers::layer(SCENE),
            Msaa::Off,
            eye,
        ))
        .with_children(|c| {
            c.spawn((
                Camera3d::default(),
                Camera { order: 1, clear_color: ClearColorConfig::None, ..default() },
                RenderTarget::Image(ImageRenderTarget { handle: color.clone(), scale_factor: 1.0 }),
                RenderLayers::layer(OVERLAY),
                Msaa::Off,
                Tonemapping::None,
            ));
            c.spawn((
                PickCamera,
                Camera3d::default(),
                // On demand: the pick pass only draws on the frame before a read (STUDIO_B_PICK=always keeps it on).
                Camera { order: -1, is_active: std::env::var("STUDIO_B_PICK").as_deref() == Ok("always"), clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
                RenderTarget::Image(ImageRenderTarget { handle: pick.clone(), scale_factor: 1.0 }),
                RenderLayers::layer(PICK),
                Msaa::Off,
                Tonemapping::None,
                DebandDither::Disabled,
            ));
        });

    commands.spawn((
        DirectionalLight { illuminance: 8000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_xyz(3.0, 6.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
        RenderLayers::layer(SCENE),
    ));

    // The scene: a floor and three overlapping-in-view cubes; ids 1.. are the pick ids.
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let floor = meshes.add(Cuboid::new(14.0, 0.1, 14.0));
    let mut next_id = 1u32;
    let mut spawn_pickable = |commands: &mut Commands, mesh: Handle<Mesh>, mat: Handle<StandardMaterial>, t: Transform, mats: &mut Assets<StandardMaterial>, name: &str| {
        let id = next_id;
        next_id += 1;
        let rgb = Color::LinearRgba(LinearRgba::new(
            (id & 0xff) as f32 / 255.0,
            ((id >> 8) & 0xff) as f32 / 255.0,
            ((id >> 16) & 0xff) as f32 / 255.0,
            1.0,
        ));
        let pick_mat = mats.add(StandardMaterial { base_color: rgb, unlit: true, ..default() });
        commands
            .spawn((Name::new(name.to_string()), Pickable(id), Mesh3d(mesh.clone()), MeshMaterial3d(mat), t, RenderLayers::layer(SCENE)))
            .with_children(|c| {
                c.spawn((Mesh3d(mesh), MeshMaterial3d(pick_mat), Transform::IDENTITY, RenderLayers::layer(PICK)));
            });
    };
    let m = |mats: &mut Assets<StandardMaterial>, c: Color| mats.add(StandardMaterial { base_color: c, ..default() });
    let grey = m(&mut mats, Color::srgb(0.6, 0.6, 0.62));
    spawn_pickable(&mut commands, floor, grey, Transform::from_xyz(0.0, -0.05, 0.0), &mut mats, "floor");
    let red = m(&mut mats, Color::srgb(0.85, 0.25, 0.2));
    let green = m(&mut mats, Color::srgb(0.25, 0.75, 0.3));
    let blue = m(&mut mats, Color::srgb(0.25, 0.4, 0.9));
    spawn_pickable(&mut commands, cube.clone(), red, Transform::from_xyz(-2.0, 0.5, 0.0), &mut mats, "cube_a");
    spawn_pickable(&mut commands, cube.clone(), green, Transform::from_xyz(0.0, 0.5, 0.0), &mut mats, "cube_b");
    // cube_c sits right behind cube_b (same screen position, further away): the nearest must win.
    spawn_pickable(&mut commands, cube.clone(), blue, Transform::from_xyz(0.0, 0.5, -3.0).with_scale(Vec3::splat(2.2)), &mut mats, "cube_c");
    // Stress: n extra cubes.
    let tiny = meshes.add(Cuboid::new(0.2, 0.2, 0.2));
    let grey2 = m(&mut mats, Color::srgb(0.7, 0.7, 0.2));
    let side = (extra.0 as f32).sqrt().ceil().max(1.0) as u32;
    for i in 0..extra.0 {
        let (x, z) = ((i % side) as f32 * 0.3 - side as f32 * 0.15, -4.0 - (i / side) as f32 * 0.3);
        spawn_pickable(&mut commands, tiny.clone(), grey2.clone(), Transform::from_xyz(x, 0.1, z), &mut mats, "extra");
    }
}

/// Window position of a pointer inside the viewport node, in image pixels.
fn local(q: &Query<(&ComputedNode, &UiGlobalTransform), With<Viewport>>, window_pos: Vec2) -> Option<Vec2> {
    let (node, gt) = q.single().ok()?;
    let size = node.size();
    let center = gt.translation;
    let tl = center - size / 2.0;
    // The window runs at scale factor 1 (override), so logical == physical pixels.
    Some(window_pos - tl)
}

// ---- pick -----------------------------------------------------------------------------------

fn request_pick(st: &mut PickState, pos: Vec2) {
    st.pending = Some((pos, Instant::now(), st.frame));
    st.armed = Some(pos);
}

fn read_pick(commands: &mut Commands, targets: &Targets, pos: Vec2) {
    let (x, y) = (pos.x as u32, pos.y as u32);
    commands.spawn(Screenshot::image(targets.pick.clone())).observe(
        move |e: On<ScreenshotCaptured>, mut st: ResMut<PickState>| {
            let img = &e.image;
            let (w, _) = (img.width(), img.height());
            let data = img.data.as_ref().expect("pixels");
            let o = ((y * w + x) * 4) as usize;
            let id = u32::from(data[o]) | (u32::from(data[o + 1]) << 8) | (u32::from(data[o + 2]) << 16);
            if let Some((_, t0, f0)) = st.pending.take() {
                st.last_latency_ms = t0.elapsed().as_secs_f32() * 1000.0;
                st.last_latency_frames = st.frame - f0;
            }
            st.last = Some((id != 0).then_some(id));
        },
    );
}

fn handle_pointer(
    mut commands: Commands,
    mut msgs: MessageReader<ViewportPointer>,
    targets: Res<Targets>,
    mut st: ResMut<PickState>,
    mut drag: ResMut<Drag>,
    cam: Query<(&Camera, &GlobalTransform), (With<EditCamera>, Without<PickCamera>)>,
    mut sel: Query<(Entity, &mut Transform), With<Selected>>,
    pickables: Query<(Entity, &Pickable)>,
    mut pick_cam: Query<&mut Camera, With<PickCamera>>,
) {
    st.frame += 1;
    // The pick pass is on only for the frame between the click and the read.
    let always = std::env::var("STUDIO_B_PICK").as_deref() == Ok("always");
    if let Some(pos) = st.armed {
        if let Ok(mut pc) = pick_cam.single_mut() {
            if !pc.is_active {
                pc.is_active = true; // draws this frame
            } else {
                st.armed = None;
                read_pick(&mut commands, &targets, pos); // the image holds that frame
            }
        }
    } else if !always && let Ok(mut pc) = pick_cam.single_mut() && pc.is_active {
        pc.is_active = false;
    }
    let Ok((camera, cam_gt)) = cam.single() else { return };
    // Resolve a finished pick into the selection.
    if let Some(res) = st.last.take() {
        for (e, _) in &sel {
            commands.entity(e).remove::<Selected>();
        }
        if let Some(id) = res
            && let Some((e, _)) = pickables.iter().find(|(_, p)| p.0 == id)
        {
            commands.entity(e).insert(Selected);
        }
        // The script reads the result back through this resource.
        commands.insert_resource(LastPick(res));
    }
    for m in msgs.read() {
        match *m {
            ViewportPointer::Press(p) => {
                // The gizmo wins over picking when the cursor is within 12 px of an arrow.
                if let Ok((e, t)) = sel.single() {
                    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                        let a = camera.world_to_viewport(cam_gt, t.translation);
                        let b = camera.world_to_viewport(cam_gt, t.translation + axis * GIZMO_LEN);
                        if let (Ok(a), Ok(b)) = (a, b)
                            && dist_point_segment(p, a, b) < 12.0
                            && let Ok(ray) = camera.viewport_to_world(cam_gt, p)
                        {
                            drag.axis = Some(axis);
                            drag.entity = Some(e);
                            drag.start_translation = t.translation;
                            drag.start_t = axis_param(ray, t.translation, axis);
                            break;
                        }
                    }
                    if drag.axis.is_some() {
                        continue;
                    }
                }
                request_pick(&mut st, p);
            }
            ViewportPointer::Drag(p) => {
                if let (Some(axis), Some(e)) = (drag.axis, drag.entity)
                    && let Ok(ray) = camera.viewport_to_world(cam_gt, p)
                    && let Ok((_, mut t)) = sel.get_mut(e)
                {
                    let tt = axis_param(ray, drag.start_translation, axis);
                    t.translation = drag.start_translation + axis * (tt - drag.start_t);
                }
            }
            ViewportPointer::Release => {
                drag.axis = None;
                drag.entity = None;
            }
        }
    }
}

#[derive(Resource)]
struct LastPick(Option<u32>);

const GIZMO_LEN: f32 = 1.6;

fn dist_point_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

/// Parameter `t` of the point on the axis line (`origin + axis * t`) that is closest to the ray.
fn axis_param(ray: Ray3d, origin: Vec3, axis: Vec3) -> f32 {
    let (d1, d2) = (*ray.direction, axis);
    let r = ray.origin - origin;
    let (a, b, c) = (d1.dot(d1), d1.dot(d2), d2.dot(d2));
    let (d, e) = (d1.dot(r), d2.dot(r));
    let denom = a * c - b * b;
    if denom.abs() < 1e-6 { 0.0 } else { (a * e - b * d) / denom }
}

fn draw_gizmo(mut gizmos: Gizmos<EditGizmos>, sel: Query<&GlobalTransform, With<Selected>>) {
    for gt in &sel {
        let o = gt.translation();
        gizmos.arrow(o, o + Vec3::X * GIZMO_LEN, Color::srgb(1.0, 0.2, 0.2));
        gizmos.arrow(o, o + Vec3::Y * GIZMO_LEN, Color::srgb(0.2, 1.0, 0.2));
        gizmos.arrow(o, o + Vec3::Z * GIZMO_LEN, Color::srgb(0.3, 0.5, 1.0));
    }
}

// ---- the scripted check ---------------------------------------------------------------------

#[derive(Default)]
struct Script {
    t0: Option<Instant>,
    frames_at_start: u32,
    times: Vec<f32>,
    results: Vec<String>,
    stage: u32,
    wait: u32,
    last_stage_frame: u32,
}

fn script(
    mut local: Local<Script>,
    mut commands: Commands,
    time: Res<Time>,
    cam: Query<(&Camera, &GlobalTransform), With<EditCamera>>,
    named: Query<(&Name, &GlobalTransform, &Transform)>,
    last: Option<Res<LastPick>>,
    st: Res<PickState>,
    mut out: MessageWriter<ViewportPointer>,
    mut exit: MessageWriter<AppExit>,
) {
    if std::env::var("STUDIO_B_SCRIPT").as_deref() == Ok("0") {
        return;
    }
    local.times.push(time.delta_secs() * 1000.0);
    let f = st.frame;
    if f < 20 {
        return;
    }
    let Ok((camera, cam_gt)) = cam.single() else { return };
    let screen = |name: &str, off: Vec3| -> Option<Vec2> {
        let (_, gt, _) = named.iter().find(|(n, _, _)| n.as_str() == name)?;
        camera.world_to_viewport(cam_gt, gt.translation() + off).ok()
    };
    let trans = |name: &str| -> Option<Vec3> { named.iter().find(|(n, _, _)| n.as_str() == name).map(|(_, _, t)| t.translation) };
    let name_of = |id: Option<u32>| -> String {
        // ids: floor 1, a 2, b 3, c 4
        match id { None => "nothing".into(), Some(1) => "floor".into(), Some(2) => "cube_a".into(), Some(3) => "cube_b".into(), Some(4) => "cube_c".into(), Some(n) => format!("#{n}") }
    };
    let waited = f - local.last_stage_frame;
    match local.stage {
        0 => {
            // Pick cube_b (in front of cube_c on the same ray).
            if let Some(p) = screen("cube_b", Vec3::ZERO) {
                out.write(ViewportPointer::Press(p));
                out.write(ViewportPointer::Release);
                local.stage = 1;
                local.last_stage_frame = f;
            }
        }
        1 => {
            if let Some(l) = &last && waited >= 1 {
                let got = name_of(l.0);
                local.results.push(format!("pick on cube_b (cube_c is behind it): got {got} in {:.1} ms / {} frames (full-frame readback)", st.last_latency_ms, st.last_latency_frames));
                commands.remove_resource::<LastPick>();
                local.stage = 2;
                local.last_stage_frame = f;
            }
        }
        2 if waited >= 3 => {
            // Drag the X arrow of the selection by 90 px to the right.
            if let (Some(a), Some(t)) = (screen("cube_b", Vec3::X * GIZMO_LEN * 0.8), trans("cube_b")) {
                local.results.push(format!("start translation {t:?}"));
                out.write(ViewportPointer::Press(a));
                out.write(ViewportPointer::Drag(a + Vec2::new(90.0, 0.0)));
                local.stage = 3;
                local.last_stage_frame = f;
            }
        }
        3 if waited >= 2 => {
            out.write(ViewportPointer::Release);
            let t = trans("cube_b").unwrap_or_default();
            local.results.push(format!("after dragging the X arrow 90 px: translation {t:?} (dx {:+.2}, dy {:+.2}, dz {:+.2})", t.x, t.y - 0.5, t.z));
            local.stage = 4;
            local.last_stage_frame = f;
        }
        4 if waited >= 2 => {
            // Click on the sky: deselects.
            out.write(ViewportPointer::Press(Vec2::new(900.0, 40.0)));
            out.write(ViewportPointer::Release);
            local.stage = 5;
            local.last_stage_frame = f;
        }
        5 => {
            if let Some(l) = &last && waited >= 1 {
                local.results.push(format!("pick on the sky: got {}", name_of(l.0)));
                commands.remove_resource::<LastPick>();
                // Re-select cube_a for the screenshot (gizmo visible).
                local.stage = 6;
                local.last_stage_frame = f;
                if let Some(p) = screen("cube_a", Vec3::ZERO) {
                    out.write(ViewportPointer::Press(p));
                    out.write(ViewportPointer::Release);
                }
            }
        }
        6 if waited >= 6 => {
            let n = local.times.len().max(1);
            let tail = &local.times[n.saturating_sub(60)..];
            let mean = tail.iter().sum::<f32>() / tail.len() as f32;
            local.results.push(format!("mean frame time over the last 60 frames: {mean:.2} ms"));
            for r in &local.results {
                println!("SPIKE_B {r}");
            }
            local.stage = 7;
            let _ = &exit;
        }
        _ => {}
    }
}

/// `STUDIO_B_SHELL=1`: the v0.8 shell as the right zone, beside the viewport (the Studio layout):
/// its Materials page lists the materials of the Edit World because both live in one `World`.
fn open_shell(mut done: Local<bool>, ui: Res<InspectorUi>, mut layout: ResMut<ShellLayout>, mut cmds: MessageWriter<InspectorUiCommand>) {
    if *done || std::env::var("STUDIO_B_SHELL").is_err() {
        return;
    }
    *done = true;
    layout.maximized = false;
    if !ui.open {
        cmds.write(InspectorUiCommand::Open(true));
    }
    cmds.write(InspectorUiCommand::Show(Panel::Materials));
}

/// `STUDIO_B_STREAM=1`: read the colour image back **every frame** (the frame-stream path of spike
/// d: what a game process would do to hand its picture to the Studio through shared memory).
fn stream(mut commands: Commands, targets: Res<Targets>, mut n: Local<u32>, mut sizes: Local<Option<std::sync::Arc<std::sync::atomic::AtomicU32>>>) {
    if std::env::var("STUDIO_B_STREAM").is_err() {
        return;
    }
    let done = sizes.get_or_insert_with(Default::default).clone();
    // At most 3 in flight, like a ring of 3 slots.
    let inflight = *n - done.load(std::sync::atomic::Ordering::Relaxed);
    if inflight >= 3 {
        return;
    }
    *n += 1;
    commands.spawn(Screenshot::image(targets.color.clone())).observe(move |e: On<ScreenshotCaptured>| {
        // The shared-memory write: one copy of the frame.
        let bytes = e.image.data.as_ref().map_or(0, |d| d.len());
        let mut sink = vec![0u8; 0];
        if let Some(d) = e.image.data.as_ref() {
            sink.extend_from_slice(d);
        }
        std::hint::black_box(&sink);
        let _ = bytes;
        let k = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if k % 100 == 0 {
            println!("SPIKE_B streamed {k} frames of {bytes} bytes");
        }
    });
}

/// `STUDIO_B_IDLE=1`: reactive winit (`WinitSettings::desktop_app`), no script, no input: how many
/// frames does the Studio run in 4 s when nothing changes? (budget of the proposal: ~0)
fn idle_probe(mut frames: Local<u32>, mut t0: Local<Option<Instant>>, mut exit: MessageWriter<AppExit>) {
    if std::env::var("STUDIO_B_IDLE").is_err() {
        return;
    }
    let t0 = t0.get_or_insert_with(Instant::now);
    *frames += 1;
    if t0.elapsed().as_secs_f32() > 4.0 {
        println!("SPIKE_B idle: {} frames in {:.1} s (reactive winit, shell closed, nothing moving)", *frames, t0.elapsed().as_secs_f32());
        exit.write(AppExit::Success);
    }
}
