//! The viewport (session S5): the Edit World seen through an editor camera, shown in the
//! Studio's document area, with picking, an outline, gizmos, a grid, view modes and scene tabs.
//!
//! ```text
//! Studio world (the Edit World)                          the Studio's window
//!   layer 0   the scene (SpawnedScene root and its entities)      ┌ toolbar ─────────────┐
//!   layer 1   editor things the camera should occlude properly:   │ ┌ ImageNode ───────┐ │
//!             the grid, the outline hulls                         │ │ edit + overlay    │ │
//!   layer 2   pick proxies (seen only by the pick camera)         │ │ cameras' image    │ │
//!   layer 3   overlay: gizmo handles, icons (always on top)       │ └───────────────────┘ │
//!                                                                 └───────────────────────┘
//! ```
//!
//! * **Cameras** ([`camera`]): the edit camera (layers 0 and 1) draws into one image; the overlay
//!   camera (layer 3) draws over it into the same image; the pick camera is off except for the
//!   frame after a click ([`pick`]).
//! * **The document is the truth.** A gizmo drag moves the spawned entities directly (a live
//!   preview that costs nothing, whatever the scene's size) and writes the document **once, on
//!   release**, as one undo step ([`SceneCmd::SetTransforms`](crate::scene_model::SceneCmd)); the
//!   world is then spawned again from the text like after any edit. A drag cancelled with `Esc`
//!   puts the preview back and writes nothing.
//! * **Selection** is the Studio's (`studio.scene.selection`), the same list the Hierarchy and
//!   Details use: a click here sends `SceneCmd::Select`, so both sides stay in step.
//! * **Everything the viewport makes** is `EditorOwned` and off layer 0 (the game layer).
//!
//! The maths of the camera ([`camera`]) and of the gizmos ([`gizmo`]) is plain Rust with unit tests;
//! the pointer plumbing turns UI pointer events into [`ViewportInput`] messages the scripted check
//! writes too.

pub mod camera;
mod ext_draw;
pub mod gizmo;
pub mod model;
pub mod pick;
pub mod ui;
pub mod view2d;

use std::collections::HashMap;

use bevy::asset::embedded_asset;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{
    ImageRenderTarget, OrthographicProjection, PerspectiveProjection, Projection, RenderTarget,
    ScalingMode,
};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::ecs::message::Messages;
use bevy::input::ButtonInput;
use bevy::input_focus::InputFocus;
use bevy::light::{AmbientLight, DirectionalLight, PointLight, SpotLight};
use bevy::math::{Affine3A, Isometry3d};
use bevy::pbr::MaterialPlugin;
use bevy::pbr::wireframe::{WireframeConfig, WireframePlugin};
use bevy::picking::events::{
    PointerDrag, PointerDragDrop, PointerDragEnd, PointerMove, PointerOut, PointerPress,
    PointerRelease, PointerScroll,
};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat, TextureUsages};
use bevy::text::EditableText;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::RequestRedraw;
use prism_scene::spawn::{EditorLocked, SceneEntityId};
use prism_studio_core::scene::TransformEdit;

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ownership::{EditorAssets, EditorOwned};
use crate::scene_model::SceneCmd;
use camera::{EditorCamera, View};
use gizmo::{Frame, Handle as GHandle, Tool};
use model::{FrameWhat, Shading, ShowItem, ViewportCmd};
use pick::HullMaterial;

/// Editor-only things the edit camera must occlude correctly: the grid, the outline hulls.
pub const LAYER_EDITOR: usize = 1;
/// Pick proxies, seen only by the pick camera.
pub const LAYER_PICK: usize = 2;
/// Gizmo handles and icons, drawn over everything.
pub const LAYER_OVERLAY: usize = 3;
/// The Studio's own 2D cameras (the window's UI camera, the UI editor's canvas). Nothing of a
/// scene is on it, so a scene's `Sprite`s (layer 0) are never drawn across the editor's panels;
/// UI is not filtered by render layers, so the chrome still draws.
pub const LAYER_CHROME: usize = 4;

/// The grid and the axes (depth tested, layer 1).
#[derive(GizmoConfigGroup, Default, Reflect)]
pub struct GridGizmos;

/// Handles, icons and the selection's bounds (always on top, layer 3).
#[derive(GizmoConfigGroup, Default, Reflect)]
pub struct OverlayGizmos;

/// The edit camera.
#[derive(Component)]
pub struct EditCamera;
/// The camera that draws the overlay over the edit camera's image.
#[derive(Component)]
pub struct OverlayCamera;

/// The UI node that shows the image and takes the pointer.
#[derive(Component)]
pub struct ViewportSurface;

/// `(document, revision)` of a spawn of the scene.
pub type Spawned = Option<(String, u64)>;
/// What a gizmo moves: scene id, entity, start state.
type Targets3 = Vec<(String, Entity, gizmo::Target)>;

/// The two images the cameras draw to.
#[derive(Clone)]
pub struct Targets {
    /// What the user sees.
    pub color: Handle<Image>,
    /// The 5 by 5 ID image.
    pub pick: Handle<Image>,
}

/// What the viewport's pointer observers (and the scripted check) feed. Positions are pixels of
/// the image (origin top left); `mods` are the keys held.
#[derive(Message, Clone, Copy, Debug)]
pub enum ViewportInput {
    /// A button went down.
    Press {
        /// Where.
        pos: Vec2,
        /// Which button.
        button: PointerButton,
        /// The keys held.
        mods: Mods,
    },
    /// The pointer moved with a button down.
    Drag {
        /// Where.
        pos: Vec2,
        /// Since the last event, pixels.
        delta: Vec2,
        /// The keys held.
        mods: Mods,
    },
    /// The button went up (or the drag ended).
    Release {
        /// Where.
        pos: Vec2,
    },
    /// The pointer moved over the viewport.
    Hover {
        /// Where.
        pos: Vec2,
    },
    /// A drag from Assets (or the Hierarchy) was dropped here.
    Drop {
        /// Where.
        pos: Vec2,
    },
    /// The pointer left.
    Leave,
    /// Scroll: positive zooms in.
    Scroll {
        /// Where.
        pos: Vec2,
        /// Notches.
        amount: f32,
    },
}

/// The modifier keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    /// `Ctrl` (snapping flips with it).
    pub ctrl: bool,
    /// `Shift`.
    pub shift: bool,
    /// `Alt` (with the left button: orbit).
    pub alt: bool,
}

/// What the camera does while a button is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Alt + left: turn around the focus.
    Orbit,
    /// Right: look around, `WASD` fly.
    Look,
    /// Middle: slide.
    Pan,
}

/// A gizmo drag in progress.
pub struct ActiveGizmo {
    drag: gizmo::Drag,
    /// The entities it moves.
    targets: Targets3,
    pivot: Vec3,
    basis: Quat,
    delta: Option<gizmo::Delta>,
    /// The spawn the drag began in (a respawn takes the entities away: the drag is over).
    spawned: u64,
}

/// The viewport's runtime state: what changes fast and is not the document's.
#[derive(Resource)]
pub struct Rt {
    /// The camera of the scene shown.
    pub cam: EditorCamera,
    /// The camera each other open scene had when it was left.
    pub cams: HashMap<String, EditorCamera>,
    /// The scene `cam` belongs to.
    pub shown: Option<String>,
    /// The image's size in pixels.
    pub size: UVec2,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    /// A viewport surface is on screen.
    pub surface: bool,
    /// The pointer is over it.
    pub hover: bool,
    /// Where, in the image.
    pub mouse: Option<Vec2>,
    /// What the camera is doing.
    pub nav: Option<Nav>,
    /// A gizmo drag.
    pub gizmo: Option<ActiveGizmo>,
    /// The handle under the pointer.
    pub hot: Option<GHandle>,
    /// The images.
    pub targets: Targets,
    /// The pick camera.
    pub pick_cam: Entity,
    pub(crate) hull_material: Handle<HullMaterial>,
    pub(crate) marker_mesh: Handle<Mesh>,
    /// Scene id to entity, for the spawned scene.
    pub by_id: HashMap<String, Entity>,
    /// The pick table: `MeshTag - 1` to scene id.
    pub table: Vec<String>,
    /// The spawn the table was built for.
    pub built_for: Spawned,
    /// The spawn generation the table was built for.
    pub built_gen: u64,
    /// The pick pass.
    pub pick: pick::PickState,
    /// The outline hulls.
    pub outlines: HashMap<Entity, Entity>,
    pub(crate) outline_key: Option<(Vec<String>, u64)>,
    shading_key: Option<(Shading, u64, bool)>,
    was_unlit: bool,
    /// The scene had no camera of its own memory: frame it once it is spawned.
    pending_frame_all: bool,
    /// Something wants the loop to keep running.
    redraw: bool,
    /// A pointer drag of an extension's tool is going on.
    ext_drag: bool,
    /// Frames the viewport state was kept (for the budget).
    pub frames: u64,
    /// 2D or 3D, from the scene's camera.
    pub mode: view2d::EditMode,
}

impl Rt {
    /// The projection the camera has now.
    pub fn view(&self) -> View {
        self.cam.view(self.size.as_vec2()).with_dpi(self.scale)
    }
}

/// Window pixels to image pixels: `window` is the pointer's logical position, the node's centre and
/// size are physical, `inverse_scale` is `ComputedNode::inverse_scale_factor`.
pub fn to_image_px(window: Vec2, center: Vec2, size: Vec2, inverse_scale: f32) -> Vec2 {
    window / inverse_scale.max(1e-6) - (center - size * 0.5)
}

// ---- the plugin -------------------------------------------------------------------------------

/// Registers the viewport.
pub fn plugin(app: &mut App) {
    embedded_asset!(app, "hull.wesl");
    app.add_plugins((
        MaterialPlugin::<HullMaterial>::default(),
        WireframePlugin::default(),
    ))
    .insert_resource(WireframeConfig {
        global: false,
        default_color: Color::srgba(0.85, 0.88, 0.95, 0.55),
        ..default()
    })
    .init_gizmo_group::<GridGizmos>()
    .init_gizmo_group::<OverlayGizmos>()
    .add_message::<ViewportInput>()
    .add_observer(on_press)
    .add_observer(on_drag)
    .add_observer(on_release)
    .add_observer(on_drag_end)
    .add_observer(on_drop)
    .add_observer(on_move)
    .add_observer(on_out)
    .add_observer(on_scroll)
    .add_observer(ui::on_step)
    .add_observer(ui::on_menu_button)
    .add_observer(ui::on_menu_chosen)
    .init_resource::<ui::ReopenMenu>()
    .init_resource::<ui::NavHints>()
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (
            ui::responsive_bar,
            ui::update_axis,
            ui::sync_mode_chrome,
            ui::sync_texts,
            ui::dismiss_popover,
            sync_show,
            sync_nav_hints,
            pixel_gate,
        ),
    )
    .add_systems(Update, ui::reopen_menu.after(crate::apply_commands))
    .add_systems(
        Update,
        (
            frame_state,
            pick::index_scene,
            input,
            keys,
            frame_request,
            apply_shading,
            sync_prefab_pill,
            apply_cameras,
            pick::sync_outline,
            draw,
            view2d::draw_sprite_outlines,
            ext_draw::draw,
            keep_running,
        )
            .chain()
            .after(crate::scene_ui::sync),
    );
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    mut editor: ResMut<EditorAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut hull_mats: ResMut<Assets<HullMaterial>>,
    mut gizmo_cfg: ResMut<GizmoConfigStore>,
    mut studio: ResMut<Studio>,
) {
    // Everything the viewport makes is the editor's (the world-ownership rule): one handle at a
    // time through `EditorAssets`, which marks it.
    let mut color = Image::new_target_texture(640, 400, TextureFormat::Rgba8UnormSrgb, None);
    color.asset_usage = bevy::asset::RenderAssetUsages::default();
    color.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let color = editor.add(&mut images, color);
    let pick_img = editor.add(&mut images, pick::pick_image());
    studio.bypass_change_detection().viewport.image = Some(color.clone());

    let (g, _) = gizmo_cfg.config_mut::<GridGizmos>();
    g.render_layers = RenderLayers::layer(LAYER_EDITOR);
    g.depth_bias = 0.0;
    g.line.width = 1.5;
    let (o, _) = gizmo_cfg.config_mut::<OverlayGizmos>();
    o.render_layers = RenderLayers::layer(LAYER_OVERLAY);
    o.depth_bias = -1.0;
    o.line.width = 2.5;

    let target = || {
        RenderTarget::Image(ImageRenderTarget {
            handle: color.clone(),
            scale_factor: 1.0,
        })
    };
    // The edit camera sees the scene (layer 0) and the editor things that sit in it (layer 1).
    commands.spawn((
        EditorOwned,
        EditCamera,
        Name::new("viewport edit camera"),
        Camera3d::default(),
        Camera {
            order: -4,
            is_active: false,
            clear_color: ClearColorConfig::Custom(LEVEL_CLEAR),
            ..default()
        },
        target(),
        RenderLayers::from_layers(&[0, LAYER_EDITOR]),
        Msaa::Sample4,
        AmbientLight {
            brightness: 400.0,
            ..default()
        },
    ));
    // The 2D edit camera: on instead of the 3D one when the scene's camera is a `Camera2d`
    // (sprites are drawn by the 2D render graph only).
    commands.spawn((
        EditorOwned,
        view2d::EditCamera2d,
        Name::new("viewport 2d edit camera"),
        Camera2d,
        Camera {
            order: -4,
            is_active: false,
            clear_color: ClearColorConfig::Custom(LEVEL_CLEAR),
            ..default()
        },
        target(),
        RenderLayers::from_layers(&[0, LAYER_EDITOR]),
        Msaa::Sample4,
    ));
    // The overlay camera draws over its image: no clear, no second tone map, the same MSAA.
    commands.spawn((
        EditorOwned,
        OverlayCamera,
        Name::new("viewport overlay camera"),
        Camera3d::default(),
        Camera {
            order: -3,
            is_active: false,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        target(),
        RenderLayers::layer(LAYER_OVERLAY),
        Msaa::Sample4,
        Tonemapping::None,
    ));
    let sky_material = editor.add(
        &mut std_mats,
        pick::pick_standard(LinearRgba::new(0.0, 0.0, 0.0, 1.0)),
    );
    let pick_cam = commands.spawn(pick::pick_camera(pick_img.clone())).id();
    // The sky: a sphere around the pick camera that is always drawn with tag 0, so a pass that
    // runs always leaves alpha at 255 and a pass that did not run (its pipeline is still compiling)
    // reads as all zeros.
    let sky = editor.add(&mut meshes, Sphere::new(1.0).mesh().ico(2).unwrap());
    commands.spawn((
        EditorOwned,
        Name::new("viewport pick sky"),
        Mesh3d(sky),
        MeshMaterial3d(sky_material),
        RenderLayers::layer(LAYER_PICK),
        bevy::light::NotShadowCaster,
        bevy::pbr::wireframe::NoWireframe,
        Transform::from_scale(Vec3::splat(50_000.0)),
        ChildOf(pick_cam),
    ));
    let marker_mesh = editor.add(&mut meshes, Sphere::new(0.22).mesh().ico(2).unwrap());
    commands.insert_resource(Rt {
        cam: EditorCamera::default(),
        cams: HashMap::new(),
        shown: None,
        size: UVec2::new(640, 400),
        scale: 1.0,
        surface: false,
        hover: false,
        mouse: None,
        nav: None,
        gizmo: None,
        hot: None,
        targets: Targets {
            color,
            pick: pick_img,
        },
        pick_cam,
        hull_material: editor.add(&mut hull_mats, HullMaterial::default()),
        marker_mesh,
        by_id: HashMap::new(),
        table: Vec::new(),
        built_for: None,
        built_gen: 0,
        pick: pick::PickState::default(),
        outlines: HashMap::new(),
        outline_key: None,
        shading_key: None,
        was_unlit: false,
        pending_frame_all: false,
        redraw: false,
        ext_drag: false,
        frames: 0,
        mode: view2d::EditMode::ThreeD,
    });
}

// ---- pointer plumbing -------------------------------------------------------------------------

fn mods(keys: &ButtonInput<KeyCode>) -> Mods {
    let any = |a, b| keys.any_pressed([a, b]);
    Mods {
        ctrl: any(KeyCode::ControlLeft, KeyCode::ControlRight)
            || (cfg!(target_os = "macos") && any(KeyCode::SuperLeft, KeyCode::SuperRight)),
        shift: any(KeyCode::ShiftLeft, KeyCode::ShiftRight),
        alt: any(KeyCode::AltLeft, KeyCode::AltRight),
    }
}

type SurfaceQ<'w, 's> =
    Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform), With<ViewportSurface>>;

fn local(q: &SurfaceQ, e: Entity, window: Vec2) -> Option<Vec2> {
    let (node, gt) = q.get(e).ok()?;
    Some(to_image_px(
        window,
        gt.translation,
        node.size(),
        node.inverse_scale_factor(),
    ))
}

fn on_press(
    ev: On<PointerPress>,
    q: SurfaceQ,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut out: MessageWriter<ViewportInput>,
) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(ViewportInput::Press {
            pos,
            button: ev.button,
            mods: keys.map(|k| mods(&k)).unwrap_or_default(),
        });
    }
}

fn on_drag(
    ev: On<PointerDrag>,
    q: SurfaceQ,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut out: MessageWriter<ViewportInput>,
) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        let scale = q
            .get(ev.entity)
            .map_or(1.0, |(n, _)| 1.0 / n.inverse_scale_factor().max(1e-6));
        out.write(ViewportInput::Drag {
            pos,
            delta: ev.delta * scale,
            mods: keys.map(|k| mods(&k)).unwrap_or_default(),
        });
    }
}

fn on_release(ev: On<PointerRelease>, q: SurfaceQ, mut out: MessageWriter<ViewportInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(ViewportInput::Release { pos });
    }
}

fn on_drag_end(ev: On<PointerDragEnd>, q: SurfaceQ, mut out: MessageWriter<ViewportInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(ViewportInput::Release { pos });
    }
}

fn on_drop(ev: On<PointerDragDrop>, q: SurfaceQ, mut out: MessageWriter<ViewportInput>) {
    if let Some(pos) = local(&q, ev.event_target(), ev.pointer.position) {
        out.write(ViewportInput::Drop { pos });
    }
}

fn on_move(ev: On<PointerMove>, q: SurfaceQ, mut out: MessageWriter<ViewportInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(ViewportInput::Hover { pos });
    }
}

fn on_out(ev: On<PointerOut>, q: SurfaceQ, mut out: MessageWriter<ViewportInput>) {
    if q.contains(ev.entity) {
        out.write(ViewportInput::Leave);
    }
}

fn on_scroll(ev: On<PointerScroll>, q: SurfaceQ, mut out: MessageWriter<ViewportInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        let amount = match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y / 40.0,
        };
        out.write(ViewportInput::Scroll { pos, amount });
    }
}

// ---- state kept in line with the Studio --------------------------------------------------------

/// The world matrix of an entity from the `Transform`s up its parents (the `GlobalTransform` is a
/// frame behind while a drag moves things).
pub fn world_affine(world: &World, e: Entity) -> Affine3A {
    let mut chain = Vec::new();
    let mut cur = Some(e);
    while let Some(c) = cur {
        chain.push(world.get::<Transform>(c).copied().unwrap_or_default());
        cur = world.get::<ChildOf>(c).map(ChildOf::parent);
    }
    chain
        .iter()
        .rev()
        .fold(Affine3A::IDENTITY, |acc, t| acc * t.compute_affine())
}

/// The size of the surface, the active flag of the cameras, the camera of the scene that is shown.
fn frame_state(world: &mut World) {
    let surface: Option<(Vec2, f32)> = world
        .query_filtered::<&ComputedNode, With<ViewportSurface>>()
        .iter(world)
        .next()
        .map(|n| (n.size(), 1.0 / n.inverse_scale_factor().max(1e-6)));
    let current = world.resource::<Studio>().scene.current.clone();
    let (ortho, fov, speed, image) = {
        let s = &world.resource::<Studio>().viewport;
        (s.orthographic, s.fov_deg, s.fly_speed, s.image.clone())
    };
    let mut resize = None;
    {
        let mut rt = world.resource_mut::<Rt>();
        rt.frames += 1;
        rt.surface = surface.is_some_and(|(s, _)| s.x >= 16.0 && s.y >= 16.0);
        if let Some((s, scale)) = surface
            && rt.surface
        {
            let want = UVec2::new(s.x.round() as u32, s.y.round() as u32).min(UVec2::splat(4096));
            rt.scale = scale;
            if want != rt.size {
                rt.size = want;
                resize = Some(want);
                rt.redraw = true;
            }
        }
        // Another scene: its camera comes back (or a first one is made and framed once spawned).
        if rt.shown != current {
            if let Some(old) = rt.shown.take() {
                let cam = rt.cam;
                rt.cams.insert(old, cam);
            }
            rt.cam = match current.as_ref().and_then(|c| rt.cams.get(c)) {
                Some(c) => *c,
                None => {
                    rt.pending_frame_all = true;
                    EditorCamera::default()
                }
            };
            rt.shown = current.clone();
            rt.gizmo = None;
            rt.nav = None;
            rt.hot = None;
        }
        rt.cam.orthographic = ortho;
        rt.cam.fov_y = fov.to_radians();
        rt.cam.fly_speed = speed;
    }
    // 2D or 3D, from the camera of the scene spawned now.
    let mode = view2d::scene_mode(world);
    {
        let mut rt = world.resource_mut::<Rt>();
        if rt.mode != mode {
            rt.mode = mode;
            rt.nav = None;
            rt.redraw = true;
        }
        if mode == view2d::EditMode::TwoD {
            view2d::pose(&mut rt.cam);
        }
    }
    // New entities spawn where the camera looks: the Studio is told without being marked changed.
    let focus = world.resource::<Rt>().cam.focus;
    if world.resource::<Studio>().viewport.focus != focus {
        world
            .resource_mut::<Studio>()
            .bypass_change_detection()
            .viewport
            .focus = focus;
    }
    if let (Some(want), Some(image)) = (resize, image) {
        let mut images = world.resource_mut::<Assets<Image>>();
        if let Some(mut img) = images.get_mut(&image) {
            img.resize(Extent3d {
                width: want.x,
                height: want.y,
                depth_or_array_layers: 1,
            });
        }
    }
    // The cameras draw only while there is a surface to show and a scene in it.
    let active = {
        let rt = world.resource::<Rt>();
        rt.surface && rt.shown.is_some()
    };
    let two_d = mode == view2d::EditMode::TwoD;
    let cams: Vec<(Entity, bool)> = world
        .query_filtered::<(Entity, Has<EditCamera>, Has<view2d::EditCamera2d>), Or<(
            With<EditCamera>,
            With<OverlayCamera>,
            With<view2d::EditCamera2d>,
        )>>()
        .iter(world)
        .map(|(e, three, two)| {
            let on = if three {
                active && !two_d
            } else if two {
                active && two_d
            } else {
                active
            };
            (e, on)
        })
        .collect();
    for (c, on) in cams {
        if let Some(mut cam) = world.get_mut::<Camera>(c)
            && cam.is_active != on
        {
            cam.is_active = on;
        }
    }
}

/// Writes the editor camera into the three cameras (the edit camera, the overlay camera over it,
/// and the pick camera, whose sub view picks out the pixels of a click).
fn apply_cameras(world: &mut World) {
    let (cam, size) = {
        let rt = world.resource::<Rt>();
        (rt.cam, rt.size)
    };
    let aspect = size.x as f32 / size.y.max(1) as f32;
    let projection = if cam.orthographic {
        Projection::Orthographic(OrthographicProjection {
            near: -100_000.0,
            far: 100_000.0,
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 2.0 * (cam.fov_y * 0.5).tan() * cam.distance,
            },
            ..OrthographicProjection::default_3d()
        })
    } else {
        Projection::Perspective(PerspectiveProjection {
            fov: cam.fov_y,
            aspect_ratio: aspect,
            near: 0.05,
            far: 100_000.0,
            ..default()
        })
    };
    let t = cam.transform();
    let pick_cam = world.resource::<Rt>().pick_cam;
    let ids: Vec<Entity> = world
        .query_filtered::<Entity, Or<(
            With<EditCamera>,
            With<OverlayCamera>,
            With<view2d::EditCamera2d>,
        )>>()
        .iter(world)
        .chain([pick_cam])
        .collect();
    for e in ids {
        let Ok(mut em) = world.get_entity_mut(e) else {
            continue;
        };
        if em.get::<Transform>().is_none_or(|x| *x != t) {
            em.insert(t);
        }
        em.insert(projection.clone());
    }
}

// ---- input --------------------------------------------------------------------------------------

/// The entities the gizmo moves and the frame it is drawn in; `None` with no tool, nothing
/// selected or everything selected locked.
fn gizmo_setup(world: &World, rt: &Rt) -> Option<(Frame, Targets3)> {
    let studio = world.resource::<Studio>();
    if studio.viewport.tool == Tool::Select || !rt.surface {
        return None;
    }
    targets_of(world, rt, &studio.scene.selection)
}

/// The gizmo frame and the targets for moving these scene entities (the locked ones and the
/// children of others in the list left out).
fn targets_of(world: &World, rt: &Rt, ids: &[String]) -> Option<(Frame, Targets3)> {
    let studio = world.resource::<Studio>();
    let movable: Vec<(String, Entity)> = ids
        .iter()
        .filter_map(|id| rt.by_id.get(id).map(|e| (id.clone(), *e)))
        .filter(|(_, e)| world.get::<EditorLocked>(*e).is_none())
        .collect();
    let set: std::collections::HashSet<Entity> = movable.iter().map(|(_, e)| *e).collect();
    // A child of a selected entity follows its parent: only the topmost move.
    let top: Vec<(String, Entity)> = movable
        .iter()
        .filter(|(_, e)| {
            let mut p = world.get::<ChildOf>(*e).map(ChildOf::parent);
            while let Some(a) = p {
                if set.contains(&a) {
                    return false;
                }
                p = world.get::<ChildOf>(a).map(ChildOf::parent);
            }
            true
        })
        .cloned()
        .collect();
    if top.is_empty() {
        return None;
    }
    let targets: Vec<_> = top
        .into_iter()
        .map(|(id, e)| {
            let local = world.get::<Transform>(e).copied().unwrap_or_default();
            let parent = world
                .get::<ChildOf>(e)
                .map_or(Affine3A::IDENTITY, |p| world_affine(world, p.parent()));
            (id, e, gizmo::Target { local, parent })
        })
        .collect();
    let pivot = targets
        .iter()
        .map(|(_, e, _)| Vec3::from(world_affine(world, *e).translation))
        .sum::<Vec3>()
        / targets.len() as f32;
    let local_space = studio.viewport.space == gizmo::Space::Local;
    let primary = studio.scene.primary().and_then(|id| rt.by_id.get(id));
    let basis = match (local_space, primary) {
        (true, Some(p)) => world_affine(world, *p).to_scale_rotation_translation().1,
        _ => Quat::IDENTITY,
    };
    Some((Frame::new(pivot, basis, !local_space, &rt.view()), targets))
}

/// The gizmo's frame for the selection, for the scripted check.
pub fn selection_frame_for_check(world: &World) -> Option<Frame> {
    gizmo_setup(world, world.resource::<Rt>()).map(|(f, _)| f)
}

fn input(world: &mut World) {
    let msgs: Vec<ViewportInput> = world
        .resource_mut::<Messages<ViewportInput>>()
        .drain()
        .collect();
    world.resource_scope(|world, mut rt: Mut<Rt>| {
        for m in msgs {
            handle(world, &mut rt, m);
        }
        // A respawn took the dragged entities away.
        let spawned = world.resource::<Studio>().scene.spawn_gen;
        if rt.gizmo.as_ref().is_some_and(|g| g.spawned != spawned) {
            rt.gizmo = None;
        }
    });
    // The pick pass: arm, read, resolve.
    if let Some((req, id)) = pick::run_pass(world) {
        match id {
            Some(id) => world.write_message(StudioCommand::Scene(SceneCmd::Select {
                id,
                extend: req.extend,
                range: false,
            })),
            None if !req.extend => world.write_message(StudioCommand::Scene(SceneCmd::Deselect)),
            None => None,
        };
    }
}

/// The point of the ground plane (`y = 0`) under a pixel.
pub(crate) fn ground_hit(view: &View, pos: Vec2) -> Option<Vec3> {
    gizmo::ray_plane(view.ray(pos), Vec3::ZERO, Vec3::Y)
}

/// A pointer event of the tool an extension made: it takes the primary button, the viewport keeps
/// the camera keys (Alt, the other buttons). `true`: the event is the tool's.
fn ext_tool(world: &mut World, rt: &mut Rt, m: &ViewportInput) -> bool {
    if !crate::ext_ui::tool_active(world) {
        rt.ext_drag = false;
        return false;
    }
    let send = |world: &mut World, rt: &Rt, kind: &str, pos: Vec2, button: i64, mods: Mods| {
        let cmd = crate::ext_ui::pointer_cmd(
            world,
            &rt.view(),
            kind,
            pos,
            button,
            [mods.shift, mods.ctrl, mods.alt],
        );
        if let Some(c) = cmd {
            world.write_message(c);
        }
    };
    match *m {
        ViewportInput::Press {
            pos,
            button: PointerButton::Primary,
            mods,
        } if !mods.alt => {
            rt.ext_drag = true;
            rt.mouse = Some(pos);
            send(world, rt, "press", pos, 0, mods);
            rt.redraw = true;
            true
        }
        ViewportInput::Drag { pos, mods, .. } if rt.ext_drag => {
            rt.mouse = Some(pos);
            send(world, rt, "drag", pos, 0, mods);
            rt.redraw = true;
            true
        }
        ViewportInput::Release { pos } if rt.ext_drag => {
            rt.ext_drag = false;
            send(world, rt, "release", pos, 0, Mods::default());
            rt.redraw = true;
            true
        }
        ViewportInput::Hover { pos } => {
            rt.hover = true;
            rt.mouse = Some(pos);
            send(world, rt, "move", pos, 0, Mods::default());
            rt.redraw = true;
            true
        }
        _ => false,
    }
}

fn handle(world: &mut World, rt: &mut Rt, m: ViewportInput) {
    if ext_tool(world, rt, &m) {
        return;
    }
    match m {
        ViewportInput::Hover { pos } => {
            rt.hover = true;
            rt.mouse = Some(pos);
            if rt.gizmo.is_none() && rt.nav.is_none() {
                let hot = gizmo_setup(world, rt).and_then(|(f, _)| {
                    let tool = world.resource::<Studio>().viewport.tool;
                    gizmo::hit(tool, &f, &rt.view(), pos)
                });
                if hot != rt.hot {
                    rt.hot = hot;
                    rt.redraw = true;
                }
            }
        }
        ViewportInput::Drop { pos } => {
            // The point under the cursor on the ground; the camera's focus when the ray misses it.
            let focus = world.resource::<Studio>().viewport.focus;
            let at = gizmo::ray_plane(rt.view().ray(pos), Vec3::ZERO, Vec3::Y).unwrap_or(focus);
            let at = at.to_array().map(|x| (x * 100.0).round() / 100.0);
            match world
                .resource::<Studio>()
                .drop_plan(&crate::drag::Target::Viewport(at))
            {
                Some(Ok(cmds)) => {
                    for c in cmds {
                        world.write_message(c);
                    }
                }
                Some(Err(why)) => crate::toasts::show(
                    world,
                    bevy_prism::inspector::widgets::kit::toast::ShowToast::warning(
                        "Cannot drop here",
                        why,
                    ),
                ),
                None => {}
            }
        }
        ViewportInput::Leave => {
            rt.hover = false;
            rt.mouse = None;
            if rt.hot.take().is_some() {
                rt.redraw = true;
            }
        }
        ViewportInput::Press { pos, button, mods } => {
            rt.hover = true;
            rt.mouse = Some(pos);
            // A press in the viewport takes the focus from a text field (as a click anywhere
            // else does): the field keeps what was typed, and the fly and tool keys are the
            // viewport's again instead of being typed into it.
            let typing = world
                .get_resource::<InputFocus>()
                .and_then(InputFocus::get)
                .is_some_and(|e| world.get::<EditableText>(e).is_some());
            if typing {
                world.resource_mut::<InputFocus>().clear();
            }
            let two_d = rt.mode == view2d::EditMode::TwoD;
            match button {
                PointerButton::Primary if mods.alt && two_d => rt.nav = Some(Nav::Pan),
                PointerButton::Primary if mods.alt => rt.nav = Some(Nav::Orbit),
                PointerButton::Primary => {
                    let tool = world.resource::<Studio>().viewport.tool;
                    let started = gizmo_setup(world, rt).and_then(|(frame, targets)| {
                        let view = rt.view();
                        let handle = gizmo::hit(tool, &frame, &view, pos)?;
                        let drag = gizmo::begin(tool, handle, frame, &view, pos)?;
                        Some(ActiveGizmo {
                            drag,
                            targets,
                            pivot: frame.origin,
                            basis: frame.basis,
                            delta: None,
                            spawned: world.resource::<Studio>().scene.spawn_gen,
                        })
                    });
                    match started {
                        Some(g) => rt.gizmo = Some(g),
                        None if two_d => press_2d(world, rt, pos, mods),
                        None => rt.pick.ask(pos, mods.ctrl || mods.shift),
                    }
                }
                PointerButton::Secondary if two_d => rt.nav = Some(Nav::Pan),
                PointerButton::Secondary => rt.nav = Some(Nav::Look),
                PointerButton::Middle => rt.nav = Some(Nav::Pan),
            }
            rt.redraw = true;
        }
        ViewportInput::Drag { pos, delta, mods } => {
            rt.mouse = Some(pos);
            let view = rt.view();
            if let Some(g) = &mut rt.gizmo {
                // Ctrl pressed or released mid-drag changes the snapping at once.
                let snap = world
                    .resource::<Studio>()
                    .viewport
                    .effective_snap(mods.ctrl);
                g.delta = gizmo::update(&g.drag, &view, pos, snap.as_ref());
                if let Some(d) = g.delta {
                    for (_, e, t) in &g.targets {
                        let new = gizmo::apply(t, &d, g.pivot, g.basis).on(t.local);
                        if let Some(mut tr) = world.get_mut::<Transform>(*e)
                            && *tr != new
                        {
                            *tr = new;
                        }
                    }
                }
            } else if let Some(nav) = rt.nav {
                let k = 1.0 / rt.scale.max(1.0);
                match nav {
                    Nav::Orbit => rt.cam.orbit(delta.x * k, delta.y * k),
                    Nav::Look => rt.cam.look(delta.x * k, delta.y * k),
                    Nav::Pan => rt.cam.pan(delta.x, delta.y, rt.size.y as f32),
                }
            }
            rt.redraw = true;
        }
        ViewportInput::Release { .. } => {
            rt.nav = None;
            if let Some(g) = rt.gizmo.take() {
                commit(world, g);
            }
            rt.redraw = true;
        }
        ViewportInput::Scroll { pos, amount } => {
            if rt.nav == Some(Nav::Look) {
                rt.cam.fly_speed = (rt.cam.fly_speed * 1.2f32.powf(amount)).clamp(0.2, 400.0);
            } else if rt.mode == view2d::EditMode::TwoD {
                let size = rt.size.as_vec2();
                view2d::zoom_at(&mut rt.cam, amount, pos, size);
            } else {
                let ray = rt.view().ray(pos).1;
                rt.cam.zoom(amount, Some(ray));
            }
            rt.redraw = true;
        }
    }
}

/// A left press in the 2D mode, off the gizmo: the sprite under it is selected (through
/// `SceneCmd::Select`, like a pick) and the press starts a drag that moves it (or the selection it
/// is part of) in XY; a press on no sprite falls back to the pick pass (meshes, markers).
fn press_2d(world: &mut World, rt: &mut Rt, pos: Vec2, mods: Mods) {
    let view = rt.view();
    let extend = mods.ctrl || mods.shift;
    let Some((id, _)) = view2d::pick_sprite(world, &view, pos) else {
        rt.pick.ask(pos, extend);
        return;
    };
    let selection = world.resource::<Studio>().scene.selection.clone();
    let ids = if selection.contains(&id) && !extend {
        selection
    } else {
        world.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: id.clone(),
            extend,
            range: false,
        }));
        if extend {
            return;
        }
        vec![id]
    };
    let started = targets_of(world, rt, &ids).and_then(|(frame, targets)| {
        let drag = gizmo::begin(Tool::Translate, GHandle::Plane(2), frame, &view, pos)?;
        Some(ActiveGizmo {
            drag,
            targets,
            pivot: frame.origin,
            basis: frame.basis,
            delta: None,
            spawned: world.resource::<Studio>().scene.spawn_gen,
        })
    });
    rt.gizmo = started;
}

/// Writes a finished drag to the document: one undo step for the whole selection.
fn commit(world: &mut World, g: ActiveGizmo) {
    let Some(delta) = g.delta else { return };
    let studio = world.resource::<Studio>();
    let tool = studio.viewport.tool;
    let name_of = |id: &str| {
        studio
            .scene
            .scene
            .as_ref()
            .and_then(|s| s.get(id))
            .map_or_else(|| id.to_string(), |e| e.name.clone())
    };
    let euler = |q: Quat| {
        let (x, y, z) = q.to_euler(EulerRot::XYZ);
        [x, y, z]
    };
    let mut edits = Vec::new();
    for (id, _, t) in &g.targets {
        let ch = gizmo::apply(t, &delta, g.pivot, g.basis);
        if ch.is_none() {
            continue;
        }
        edits.push(TransformEdit {
            id: id.clone(),
            translation: ch.translation.map(|v| v.to_array()),
            rotation: ch.rotation.map(euler),
            scale: ch.scale.map(|v| v.to_array()),
        });
    }
    if edits.is_empty() {
        return;
    }
    let verb = match tool {
        Tool::Rotate => "Rotate",
        Tool::Scale => "Scale",
        _ => "Move",
    };
    let what = match edits.as_slice() {
        [one] => name_of(&one.id),
        many => format!("{} entities", many.len()),
    };
    world.write_message(StudioCommand::Scene(SceneCmd::SetTransforms {
        label: format!("{verb} {what}"),
        edits,
    }));
}

/// The keys: tools, frame, cancel, and fly while the right button is down.
fn keys(world: &mut World) {
    let Some(k) = world.get_resource::<ButtonInput<KeyCode>>() else {
        return;
    };
    let k = k.clone();
    let typing = world
        .get_resource::<InputFocus>()
        .and_then(InputFocus::get)
        .is_some_and(|e| world.get::<EditableText>(e).is_some());
    let (hover, nav, dragging) = {
        let rt = world.resource::<Rt>();
        (rt.hover, rt.nav, rt.gizmo.is_some())
    };
    if typing || !(hover || nav.is_some() || dragging) {
        return;
    }
    let m = mods(&k);
    if k.just_pressed(KeyCode::Escape) && dragging {
        // Put the preview back: nothing was written.
        let g = world.resource_mut::<Rt>().gizmo.take();
        if let Some(g) = g {
            for (_, e, t) in &g.targets {
                if let Some(mut tr) = world.get_mut::<Transform>(*e) {
                    *tr = t.local;
                }
            }
        }
        world.resource_mut::<Rt>().redraw = true;
        return;
    }
    if nav == Some(Nav::Look) {
        let mut v = Vec3::ZERO;
        for (key, dir) in [
            (KeyCode::KeyW, Vec3::NEG_Z),
            (KeyCode::KeyS, Vec3::Z),
            (KeyCode::KeyA, Vec3::NEG_X),
            (KeyCode::KeyD, Vec3::X),
            (KeyCode::KeyE, Vec3::Y),
            (KeyCode::KeyQ, Vec3::NEG_Y),
        ] {
            if k.pressed(key) {
                v += dir;
            }
        }
        if v != Vec3::ZERO {
            let dt = world.resource::<Time>().delta_secs().min(0.1);
            let mut rt = world.resource_mut::<Rt>();
            rt.cam.fly(v, dt, m.shift);
            rt.redraw = true;
        }
        return;
    }
    if m.ctrl || m.alt || dragging {
        return;
    }
    for tool in Tool::ALL {
        let key = match tool {
            Tool::Select => KeyCode::KeyQ,
            Tool::Translate => KeyCode::KeyW,
            Tool::Rotate => KeyCode::KeyE,
            Tool::Scale => KeyCode::KeyR,
        };
        if k.just_pressed(key) {
            world.write_message(StudioCommand::Viewport(ViewportCmd::SetTool(tool)));
        }
    }
    if k.just_pressed(KeyCode::KeyG) {
        world.write_message(StudioCommand::Viewport(ViewportCmd::ToggleHideAll));
    }
    if k.just_pressed(KeyCode::KeyF) {
        let what = if m.shift {
            FrameWhat::All
        } else {
            FrameWhat::Selection
        };
        world.write_message(StudioCommand::Viewport(ViewportCmd::Frame(what)));
    }
}

/// `F`: the camera goes to the selection (or the scene).
fn frame_request(world: &mut World) {
    // a click on the axis gizmo: look at the scene from that side
    let side = world
        .resource_mut::<Studio>()
        .bypass_change_detection()
        .viewport
        .view_request
        .take();
    if let Some(side) = side {
        let mut rt = world.resource_mut::<Rt>();
        rt.cam.look_from(side);
        rt.redraw = true;
    }
    let mut what = world
        .resource_mut::<Studio>()
        .bypass_change_detection()
        .viewport
        .frame_request
        .take();
    {
        // A scene that was just spawned for the first time is framed once.
        let rt = world.resource::<Rt>();
        if what.is_none() && rt.pending_frame_all && !rt.by_id.is_empty() && rt.built_for.is_some()
        {
            what = Some(FrameWhat::All);
        }
    }
    let Some(what) = what else { return };
    let ids: Vec<String> = {
        let s = world.resource::<Studio>();
        match what {
            FrameWhat::Selection if !s.scene.selection.is_empty() => s.scene.selection.clone(),
            _ => world.resource::<Rt>().by_id.keys().cloned().collect(),
        }
    };
    let aspect = {
        let rt = world.resource::<Rt>();
        rt.size.x as f32 / rt.size.y.max(1) as f32
    };
    if let Some((center, radius)) = bounds(world, &ids) {
        let mut rt = world.resource_mut::<Rt>();
        rt.cam.frame(center, radius, aspect);
        rt.pending_frame_all = false;
        rt.redraw = true;
    } else if what == FrameWhat::All {
        world.resource_mut::<Rt>().pending_frame_all = false;
    }
}

/// The sphere around the entities (and what is under them): from their meshes' bounds where there
/// are any, else half a unit around the point.
pub fn bounds(world: &mut World, ids: &[String]) -> Option<(Vec3, f32)> {
    let roots: Vec<Entity> = {
        let rt = world.resource::<Rt>();
        ids.iter()
            .filter_map(|i| rt.by_id.get(i).copied())
            .collect()
    };
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let mut any = false;
    let mut stack = roots;
    while let Some(e) = stack.pop() {
        if let Some(c) = world.get::<Children>(e) {
            stack.extend(c.iter());
        }
        if world.get::<SceneEntityId>(e).is_none() {
            continue;
        }
        let a = world_affine(world, e);
        let (centre, ext) = match world.get::<Aabb>(e) {
            Some(b) => {
                let m = a.matrix3.abs();
                (
                    Vec3::from(a.transform_point3a(b.center)),
                    Vec3::from(m * b.half_extents),
                )
            }
            None => (a.translation.into(), Vec3::splat(0.5)),
        };
        lo = lo.min(centre - ext);
        hi = hi.max(centre + ext);
        any = true;
    }
    any.then(|| ((lo + hi) * 0.5, ((hi - lo) * 0.5).length().max(0.25)))
}

/// The key light of **Prefab mode** (F2): a prefab is edited alone, in a neutral environment, so
/// it gets a sun of the editor's own (never saved, never picked) and a plain backdrop.
#[derive(Component)]
struct PrefabEnvLight;

/// The pill that says "Prefab mode" (built with the viewport region, shown by [`sync_prefab_pill`]).
#[derive(Component)]
pub struct PrefabPill;

/// Its text.
#[derive(Component)]
pub struct PrefabPillText;

/// Shows the pill and names the prefab while a `.prefab.ron` is the scene shown.
fn sync_prefab_pill(
    studio: Res<Studio>,
    mut pills: Query<&mut Node, With<PrefabPill>>,
    mut texts: Query<&mut Text, With<PrefabPillText>>,
) {
    let on = prefab_mode(&studio);
    for mut n in &mut pills {
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    if on {
        let name = studio
            .scene
            .current
            .as_deref()
            .and_then(|r| r.rsplit('/').next())
            .unwrap_or("prefab");
        let want = format!("Prefab mode \u{b7} {name} \u{b7} shown alone");
        for mut t in &mut texts {
            if t.0 != want {
                t.0 = want.clone();
            }
        }
    }
}

/// The backdrop of a level and of a prefab.
const LEVEL_CLEAR: Color = Color::srgb(0.16, 0.17, 0.2);
const PREFAB_CLEAR: Color = Color::srgb(0.30, 0.32, 0.36);

/// How many Prefab-mode key lights the Edit World has (the scripted check reads it).
pub fn prefab_light_count(world: &mut World) -> usize {
    world
        .query_filtered::<Entity, With<PrefabEnvLight>>()
        .iter(world)
        .count()
}

/// Whether the scene shown is a prefab (`.prefab.ron`): Prefab mode.
pub fn prefab_mode(studio: &Studio) -> bool {
    studio
        .scene
        .current
        .as_deref()
        .is_some_and(prism_studio_core::prefab::is_prefab_path)
}

/// Lit, unlit or wireframe: the camera's ambient light, the scene's lights, the wire layer. In
/// Prefab mode also the neutral environment: a key light and a plain backdrop.
fn apply_shading(world: &mut World) {
    let (shading, spawned, prefab) = {
        let s = world.resource::<Studio>();
        (s.viewport.shading, s.scene.spawn_gen, prefab_mode(s))
    };
    let key = (shading, spawned, prefab);
    if world.resource::<Rt>().shading_key.as_ref() == Some(&key) {
        return;
    }
    // the environment of Prefab mode: made once, taken away when a level is shown again
    let env: Vec<Entity> = world
        .query_filtered::<Entity, With<PrefabEnvLight>>()
        .iter(world)
        .collect();
    if prefab && shading != Shading::Unlit {
        if env.is_empty() {
            world.spawn((
                EditorOwned,
                PrefabEnvLight,
                Name::new("prefab key light"),
                DirectionalLight {
                    illuminance: 9_000.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.9, 0.6, 0.0)),
            ));
        }
    } else {
        for e in env {
            world.despawn(e);
        }
    }
    {
        let mut cams = world.query_filtered::<&mut Camera, With<EditCamera>>();
        for mut cam in cams.iter_mut(world) {
            cam.clear_color =
                ClearColorConfig::Custom(if prefab { PREFAB_CLEAR } else { LEVEL_CLEAR });
        }
    }
    let lights: Vec<Entity> = world
        .query_filtered::<Entity, (
            With<SceneEntityId>,
            Or<(With<PointLight>, With<DirectionalLight>, With<SpotLight>)>,
        )>()
        .iter(world)
        .collect();
    let was_unlit = world.resource::<Rt>().was_unlit;
    if shading == Shading::Unlit {
        for l in &lights {
            world.entity_mut(*l).insert(Visibility::Hidden);
        }
    } else if was_unlit {
        // The lights come back as the document says: spawn the scene again.
        world
            .resource_mut::<Studio>()
            .bypass_change_detection()
            .scene
            .spawned_at = None;
    }
    world.resource_mut::<WireframeConfig>().global = shading == Shading::Wireframe;
    let brightness = match shading {
        Shading::Unlit => 2200.0,
        _ if lights.is_empty() => 450.0,
        _ => 120.0,
    };
    let cams: Vec<Entity> = world
        .query_filtered::<Entity, With<EditCamera>>()
        .iter(world)
        .collect();
    for c in cams {
        if let Some(mut a) = world.get_mut::<AmbientLight>(c) {
            a.brightness = brightness;
        }
    }
    let mut rt = world.resource_mut::<Rt>();
    rt.was_unlit = shading == Shading::Unlit;
    rt.shading_key = Some(key);
    rt.redraw = true;
}

/// While something is going on the loop must not go back to sleep (the Studio draws on demand).
fn keep_running(world: &mut World) {
    let busy = {
        let rt = world.resource::<Rt>();
        rt.redraw || rt.pick.busy() || rt.gizmo.is_some() || rt.nav.is_some()
    };
    if busy {
        world.write_message(RequestRedraw);
    }
    world.resource_mut::<Rt>().redraw = false;
}

// ---- the Show menu's memory, the hint's, the Pixel card's gate -------------------------------------

/// What `sync_show` knows between frames: the project the Show choices were read for, and what was
/// last written.
#[derive(Default)]
struct ShowSync {
    root: Option<std::path::PathBuf>,
    saved: Option<prism_studio_core::show::ShowFile>,
}

/// Reads the Show choices when a project opens and writes them (`.prism/show.ron`) when they change.
fn sync_show(studio: ResMut<Studio>, mut st: Local<ShowSync>) {
    let s: &Studio = &studio;
    let root = s.session().map(|x| x.project().root().to_path_buf());
    if root != st.root {
        st.root.clone_from(&root);
        st.saved = None;
        if let Some(root) = root {
            let f = prism_studio_core::show::ShowFile::load(&root);
            st.saved = Some(f.clone());
            let mut studio = studio;
            studio.viewport.apply_file(&f);
            studio.viewport.pixel_inspector = false;
        }
        return;
    }
    let (Some(root), Some(saved)) = (&st.root, &st.saved) else {
        return;
    };
    let now = s.viewport.to_file();
    if &now != saved {
        if let Err(e) = now.save(root) {
            warn!("the Show choices were not saved: {e}");
        }
        st.saved = Some(now);
    }
}

/// The navigation hint's use count: read from the person's file once, written when it grows.
fn sync_nav_hints(
    mut hints: ResMut<ui::NavHints>,
    mut studio: ResMut<Studio>,
    mut started: Local<bool>,
) {
    if !*started {
        *started = true;
        hints.uses = studio.welcome.onboarding.nav_hints;
    }
    if hints.dirty {
        hints.dirty = false;
        studio.welcome.onboarding.nav_hints = hints.uses;
        studio.save_onboarding();
    }
}

/// Prism's pixel inspector card opens on a click that lands on no control, which in the Studio is
/// a click on a label or an empty corner: it opened by accident (UX review B10). It opens only
/// while Show > Developer > Pixel inspector is on.
fn pixel_gate(
    studio: Res<Studio>,
    state: Option<ResMut<bevy_prism::inspector::panels::pixel_card::PixelCardState>>,
    cards: Query<Entity, With<bevy_prism::inspector::panels::pixel_card::PixelCard>>,
    mut commands: Commands,
) {
    if studio.viewport.pixel_inspector {
        return;
    }
    if let Some(mut st) = state
        && st.open
    {
        st.open = false;
    }
    for e in &cards {
        commands.entity(e).despawn();
    }
}

// ---- drawing ------------------------------------------------------------------------------------

pub(crate) const AXIS_COLORS: [Color; 3] = [
    Color::srgb(0.95, 0.27, 0.27),
    Color::srgb(0.38, 0.85, 0.32),
    Color::srgb(0.3, 0.52, 1.0),
];
const HOT: Color = Color::srgb(1.0, 0.92, 0.25);
pub(crate) const SELECTED: Color = Color::srgb(1.0, 0.62, 0.12);

/// The grid's spacing for a camera `distance` from the focus, and how far the finer level has
/// faded in (0 is just the coarse level, 1 is both fully drawn).
pub fn grid_levels(distance: f32) -> (f32, f32) {
    let t = (distance.max(0.01) * 0.3).log10();
    let level = t.floor();
    (10f32.powf(level), 1.0 - (t - level))
}

type IconQ<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GlobalTransform,
        &'static SceneEntityId,
        Option<&'static PointLight>,
        Option<&'static DirectionalLight>,
        Option<&'static SpotLight>,
        Option<&'static Camera3d>,
    ),
    Without<Mesh3d>,
>;

#[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
fn draw(
    mut grid: Gizmos<GridGizmos>,
    mut over: Gizmos<OverlayGizmos>,
    rt: Res<Rt>,
    studio: Res<Studio>,
    transforms: Query<(&Transform, Option<&ChildOf>)>,
    icons: IconQ,
    locked: Query<(), With<EditorLocked>>,
) {
    if !rt.surface || rt.shown.is_none() {
        return;
    }
    let view = rt.view();
    let cam = &rt.cam;
    let s = &studio.viewport;
    if s.shows(ShowItem::Grid) {
        if rt.mode == view2d::EditMode::TwoD {
            view2d::draw_grid(&mut grid, cam);
        } else {
            draw_grid(&mut grid, cam);
        }
    }
    // Icons for what has no mesh: lights, cameras, empties.
    let selected: std::collections::HashSet<&str> =
        studio.scene.selection.iter().map(String::as_str).collect();
    for (e, gt, id, point, sun, spot, camera) in &icons {
        // Show: lights, cameras and the other icons are three switches, and "Only selected" limits them
        let item = if point.is_some() || spot.is_some() || sun.is_some() {
            ShowItem::Lights
        } else if camera.is_some() {
            ShowItem::Cameras
        } else {
            ShowItem::Icons
        };
        if !s.shows(item) || (s.only_selected && !selected.contains(id.0.as_str())) {
            continue;
        }
        let p = gt.translation();
        let k = view.world_per_px(p) * view.dpi;
        let on = selected.contains(id.0.as_str());
        let color = if on {
            SELECTED
        } else if locked.contains(e) {
            Color::srgba(0.6, 0.62, 0.68, 0.45)
        } else {
            Color::srgb(0.78, 0.8, 0.88)
        };
        let face = Isometry3d::new(p, cam.rotation());
        if point.is_some() || spot.is_some() || sun.is_some() {
            over.circle(face, k * 9.0, color);
            over.circle(face, k * 3.0, color);
            for n in 0..8 {
                let a = n as f32 * std::f32::consts::FRAC_PI_4;
                let d = cam.rotation() * Vec3::new(a.cos(), a.sin(), 0.0);
                over.line(p + d * k * 12.0, p + d * k * 16.0, color);
            }
            if sun.is_some() || spot.is_some() {
                let dir = gt.rotation() * Vec3::NEG_Z;
                over.arrow(p, p + dir * k * 60.0, color);
            }
        } else if camera.is_some() {
            let (r, f) = (gt.rotation(), -(gt.rotation() * Vec3::Z));
            let (w, h, d) = (k * 14.0, k * 9.0, k * 22.0);
            let c = |x: f32, y: f32| p + r * Vec3::new(x, y, 0.0) + f * d;
            let corners = [c(-w, -h), c(w, -h), c(w, h), c(-w, h)];
            for i in 0..4 {
                over.line(p, corners[i], color);
                over.line(corners[i], corners[(i + 1) % 4], color);
            }
        } else {
            over.cross(Isometry3d::from_translation(p), k * 8.0, color);
        }
    }
    // The gizmo of the selection, where the drag has it.
    if s.tool == Tool::Select {
        return;
    }
    let tool = s.tool;
    let (frame, active) = match &rt.gizmo {
        Some(g) => {
            let mut f = g.drag.frame;
            if let Some(gizmo::Delta::Translate(d)) = g.delta {
                f.origin += d;
            }
            (Some(f), Some(g.drag.handle))
        }
        None => (
            selection_frame(&rt, &studio, &transforms, &locked, &view),
            None,
        ),
    };
    let Some(f) = frame else { return };
    let hot = active.or(rt.hot);
    let col = |h: GHandle, base: Color| if hot == Some(h) { HOT } else { base };
    match tool {
        Tool::Select => {}
        Tool::Translate | Tool::Scale => {
            let gap = if tool == Tool::Scale {
                gizmo::SCALE_GAP
            } else {
                0.0
            };
            for i in 0..3 {
                let c = col(GHandle::Axis(i), AXIS_COLORS[i]);
                let a = f.origin + f.axis(i) * f.len * gap;
                let b = f.origin + f.axis(i) * f.len;
                if tool == Tool::Translate {
                    over.arrow(a, b, c).with_tip_length(f.len * 0.2);
                } else {
                    over.line(a, b, c);
                    over.cube(
                        Transform::from_translation(b)
                            .with_rotation(f.basis)
                            .with_scale(Vec3::splat(f.len * 0.1)),
                        c,
                    );
                }
            }
            if tool == Tool::Translate {
                for k in 0..3 {
                    let q = gizmo::plane_quad(&f, k);
                    let c = col(GHandle::Plane(k), AXIS_COLORS[k].with_alpha(0.9));
                    over.linestrip([q[0], q[1], q[2], q[3], q[0]], c);
                }
            } else {
                let c = col(GHandle::Uniform, Color::srgb(0.9, 0.9, 0.95));
                over.cube(
                    Transform::from_translation(f.origin)
                        .with_rotation(f.basis)
                        .with_scale(Vec3::splat(f.len * 0.14)),
                    c,
                );
            }
        }
        Tool::Rotate => {
            for k in 0..3 {
                let c = col(GHandle::Ring(k), AXIS_COLORS[k]);
                let pts = gizmo::ring_points(&f, k);
                // The far half is faint; the near half is the handle.
                over.linestrip(pts.iter().copied(), c.with_alpha(0.28));
                for w in pts.windows(2) {
                    if gizmo::faces_camera(&f, &view, w[0]) && gizmo::faces_camera(&f, &view, w[1])
                    {
                        over.line(w[0], w[1], c);
                    }
                }
            }
        }
    }
}

/// The selection's world matrix from the `Transform`s (it follows a preview at once).
fn chain_affine(transforms: &Query<(&Transform, Option<&ChildOf>)>, e: Entity) -> Option<Affine3A> {
    let mut chain = Vec::new();
    let mut cur = Some(e);
    while let Some(c) = cur {
        let (t, p) = transforms.get(c).ok()?;
        chain.push(*t);
        cur = p.map(ChildOf::parent);
    }
    Some(
        chain
            .iter()
            .rev()
            .fold(Affine3A::IDENTITY, |acc, t| acc * t.compute_affine()),
    )
}

/// The gizmo's frame for the selection.
fn selection_frame(
    rt: &Rt,
    studio: &Studio,
    transforms: &Query<(&Transform, Option<&ChildOf>)>,
    locked: &Query<(), With<EditorLocked>>,
    view: &View,
) -> Option<Frame> {
    let ents: Vec<(Entity, Affine3A)> = studio
        .scene
        .selection
        .iter()
        .filter_map(|id| rt.by_id.get(id).copied())
        .filter(|e| !locked.contains(*e))
        .filter_map(|e| chain_affine(transforms, e).map(|a| (e, a)))
        .collect();
    if ents.is_empty() {
        return None;
    }
    let pivot = ents
        .iter()
        .map(|(_, a)| Vec3::from(a.translation))
        .sum::<Vec3>()
        / ents.len() as f32;
    let local = studio.viewport.space == gizmo::Space::Local;
    let primary = studio.scene.primary().and_then(|id| rt.by_id.get(id));
    let basis = match (local, primary.and_then(|p| chain_affine(transforms, *p))) {
        (true, Some(a)) => a.to_scale_rotation_translation().1,
        _ => Quat::IDENTITY,
    };
    Some(Frame::new(pivot, basis, !local, view))
}

fn draw_grid(g: &mut Gizmos<GridGizmos>, cam: &EditorCamera) {
    let (step, fine) = grid_levels(cam.distance);
    let n = 30i32;
    let coarse = step * 10.0;
    let snap = |v: f32, s: f32| (v / s).round() * s;
    let centre = Vec3::new(snap(cam.focus.x, coarse), 0.0, snap(cam.focus.z, coarse));
    let reach = n as f32 * step;
    for (s, level_alpha) in [(step, fine), (coarse, 1.0)] {
        if level_alpha < 0.03 {
            continue;
        }
        let cells = (reach / s).ceil() as i32;
        let extent = cells as f32 * s;
        for i in -cells..=cells {
            let off = i as f32 * s;
            // The farther a line, the fainter.
            let fade = (1.0 - (off.abs() / extent.max(1e-3)))
                .clamp(0.0, 1.0)
                .powf(1.3);
            let major = s == coarse;
            let a = fade * level_alpha * if major { 0.55 } else { 0.3 };
            if a < 0.01 {
                continue;
            }
            let color = Color::srgba(0.62, 0.64, 0.72, a);
            let (x, z) = (centre.x + off, centre.z + off);
            g.line(
                Vec3::new(x, 0.0, centre.z - extent),
                Vec3::new(x, 0.0, centre.z + extent),
                color,
            );
            g.line(
                Vec3::new(centre.x - extent, 0.0, z),
                Vec3::new(centre.x + extent, 0.0, z),
                color,
            );
        }
    }
    // The axes: X red and Z blue along the ground, Y green up.
    let l = coarse * 3.0;
    g.line(
        Vec3::new(-l, 0.0, 0.0),
        Vec3::new(l, 0.0, 0.0),
        AXIS_COLORS[0].with_alpha(0.7),
    );
    g.line(
        Vec3::new(0.0, 0.0, -l),
        Vec3::new(0.0, 0.0, l),
        AXIS_COLORS[2].with_alpha(0.7),
    );
    g.line(
        Vec3::ZERO,
        Vec3::new(0.0, step * 2.0, 0.0),
        AXIS_COLORS[1].with_alpha(0.7),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_steps_by_tens_and_fades_between_levels() {
        let (s1, f1) = grid_levels(3.0);
        let (s2, _) = grid_levels(30.0);
        let (s3, _) = grid_levels(300.0);
        assert!((s2 / s1 - 10.0).abs() < 1e-3 && (s3 / s2 - 10.0).abs() < 1e-3);
        assert!((0.0..=1.0).contains(&f1));
        // Zooming in slowly: the step is the same, the fine level fades in.
        let (sa, fa) = grid_levels(20.0);
        let (sb, fb) = grid_levels(24.0);
        assert_eq!(sa, sb);
        assert!(fb < fa);
    }

    #[test]
    fn the_pointer_maps_to_image_pixels_at_any_scale() {
        // A node centred at (500, 300) physical, 800 by 400, so its top left is (100, 100)
        // physical: on a 2x display that is (50, 50) logical, which is image pixel (0, 0).
        let c = Vec2::new(500.0, 300.0);
        let s = Vec2::new(800.0, 400.0);
        assert!(to_image_px(Vec2::new(50.0, 50.0), c, s, 0.5).length() < 1e-4);
        // The node's centre, (250, 150) logical, is the middle of the image.
        let p = to_image_px(Vec2::new(250.0, 150.0), c, s, 0.5);
        assert!((p - Vec2::new(400.0, 200.0)).length() < 1e-3, "{p}");
        // At 1x the pointer is the position less the corner.
        let p = to_image_px(
            Vec2::new(150.0, 120.0),
            Vec2::new(300.0, 200.0),
            Vec2::new(300.0, 200.0),
            1.0,
        );
        assert_eq!(p, Vec2::new(0.0, 20.0));
    }
}
