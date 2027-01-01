//! The canvas: the UI document drawn to **the tab's own render target** (U2).
//!
//! A camera of its own renders into an image of the document's resolution; the Studio window only
//! shows that image (a node of the tab), so a game's UI never draws over the Studio. The document is
//! spawned again, from the scene the Hierarchy reads, whenever anything it is made of changes: the
//! text, a style sheet, the sample data, the state shown. The boxes the UI layout gives the widgets are
//! read back each frame ([`Laid`]) and are what picking, the outlines and the handles use.

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::ui::{ComputedNode, UiGlobalTransform, UiTargetCamera};
use prism_scene::Value;
use prism_scene::sdm::{ComponentData, SceneEntity};
use prism_scene::spawn::{SceneEntityId, SpawnOptions, spawn_scene};
use prism_scene::ui::{self, WidgetKind};
use prism_studio_core::ui_edit::{self, Backdrop, Laid, Rect};

use super::model::PreviewState;
use crate::model::{Studio, ViewMode};
use crate::ownership::{EditorAssets, EditorOwned};

/// The camera that draws the document.
#[derive(Component)]
pub struct CanvasCamera;

/// The node the document is drawn under: as large as the render target.
#[derive(Component)]
pub struct CanvasStage;

/// The id of the document entity a canvas node was made from.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct CanvasId(pub String);

/// Every entity of the drawn document (and of its parts and backdrop).
#[derive(Component)]
pub struct CanvasNode;

/// What the canvas has made.
#[derive(Resource, Default)]
pub struct CanvasWorld {
    /// The image the camera draws to.
    pub image: Option<Handle<Image>>,
    /// Its size.
    pub size: UVec2,
    /// The camera.
    pub camera: Option<Entity>,
    /// The stage.
    pub stage: Option<Entity>,
    /// What the document was last drawn from.
    pub built: String,
    /// How many times the document was drawn (a check waits on it).
    pub builds: u64,
    /// The UI scale the target was made for.
    pub scale: f32,
    /// What the last build said went wrong.
    pub problems: Vec<String>,
}

/// Registers the canvas.
pub fn plugin(app: &mut App) {
    app.init_resource::<CanvasWorld>()
        .add_systems(Update, sync.after(crate::sync_regions));
}

fn make_image(world: &mut World, w: u32, h: u32) -> Handle<Image> {
    let mut img = Image::new_target_texture(w, h, TextureFormat::Rgba8UnormSrgb, None);
    img.asset_usage = bevy::asset::RenderAssetUsages::default();
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    world.resource_scope::<EditorAssets, _>(|world, mut editor| {
        let mut images = world.resource_mut::<Assets<Image>>();
        editor.add(&mut images, img)
    })
}

fn target(handle: &Handle<Image>, ui_scale: f32) -> RenderTarget {
    RenderTarget::Image(ImageRenderTarget {
        handle: handle.clone(),
        // the UI scale multiplies every layout: the target undoes it so one document pixel is one
        // pixel of the image
        scale_factor: 1.0 / ui_scale.max(0.01),
    })
}

/// Whether the UI editor is on screen.
fn shown(studio: &Studio) -> bool {
    studio.is_open()
        && !studio.view.game
        && studio.view.mode == ViewMode::Ui
        && studio.ui_doc().is_some()
}

/// The system: the camera, the image, the document, the boxes.
pub fn sync(world: &mut World) {
    let show = shown(world.resource::<Studio>());
    let ui_scale = world.get_resource::<UiScale>().map_or(1.0, |s| s.0);
    // the camera and the stage exist once
    if world.resource::<CanvasWorld>().camera.is_none() {
        let (w, h) = {
            let c = world.resource::<Studio>().ui.canvas;
            (c.w, c.h)
        };
        let image = make_image(world, w, h);
        let cam = world
            .spawn((
                EditorOwned,
                CanvasCamera,
                Name::new("ui canvas camera"),
                Camera2d,
                bevy::camera::visibility::RenderLayers::layer(crate::viewport::LAYER_CHROME),
                Camera {
                    order: -6,
                    is_active: false,
                    clear_color: ClearColorConfig::Custom(Color::BLACK),
                    ..default()
                },
                target(&image, ui_scale),
            ))
            .id();
        let stage = world
            .spawn((
                EditorOwned,
                CanvasStage,
                Name::new("ui canvas stage"),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(w as f32),
                    height: Val::Px(h as f32),
                    ..default()
                },
                UiTargetCamera(cam),
            ))
            .id();
        let mut cw = world.resource_mut::<CanvasWorld>();
        cw.image = Some(image);
        cw.size = UVec2::new(w, h);
        cw.camera = Some(cam);
        cw.stage = Some(stage);
        cw.scale = ui_scale;
    }
    let (cam, stage) = {
        let cw = world.resource::<CanvasWorld>();
        (cw.camera.expect("made"), cw.stage.expect("made"))
    };
    if let Some(mut c) = world.get_mut::<Camera>(cam)
        && c.is_active != show
    {
        c.is_active = show;
    }
    if !show {
        return;
    }
    // the stored views (sheets, controller, prefabs) follow their files
    let key = {
        let s = world.resource::<Studio>();
        format!("{:?}:{}", s.scene.read_at(), s.scripts.rev)
    };
    {
        let mut studio = world.resource_mut::<Studio>();
        let studio = studio.bypass_change_detection();
        if studio.ui.synced != key {
            studio.sync_ui();
            studio.ui.synced = key.clone();
        }
    }
    // the image follows the resolution
    let want = {
        let c = world.resource::<Studio>().ui.canvas;
        UVec2::new(c.w, c.h)
    };
    let (have, scale) = {
        let cw = world.resource::<CanvasWorld>();
        (cw.size, cw.scale)
    };
    if have != want || (scale - ui_scale).abs() > 1e-4 {
        let image = if have != want {
            make_image(world, want.x, want.y)
        } else {
            world.resource::<CanvasWorld>().image.clone().expect("made")
        };
        if let Some(mut t) = world.get_mut::<RenderTarget>(cam) {
            *t = target(&image, ui_scale);
        }
        if let Some(mut n) = world.get_mut::<Node>(stage) {
            n.width = Val::Px(want.x as f32);
            n.height = Val::Px(want.y as f32);
        }
        let mut cw = world.resource_mut::<CanvasWorld>();
        cw.image = Some(image);
        cw.size = want;
        cw.scale = ui_scale;
        cw.built.clear();
        // the surface shows another image
        world.resource_mut::<Studio>().ui.revs.bar += 1;
        world.resource_mut::<Studio>().revs.doc += 1;
    }
    // the document
    let stamp = {
        let s = world.resource::<Studio>();
        let sel = if s.ui.preview == PreviewState::None {
            String::new()
        } else {
            s.scene.selection.join(",")
        };
        format!(
            "{key}|{}|{}|{}|{sel}|{:?}|{:?}|{}",
            s.ui.revs.canvas,
            s.ui.canvas.w,
            s.ui.canvas.h,
            s.ui.backdrop,
            s.ui.preview,
            s.ui.sample_text
        )
    };
    if world.resource::<CanvasWorld>().built != stamp {
        build(world, stage);
        let mut cw = world.resource_mut::<CanvasWorld>();
        cw.built = stamp;
        cw.builds += 1;
    }
    read_boxes(world, stage);
}

/// Draws the document again under the stage.
fn build(world: &mut World, stage: Entity) {
    let kids: Vec<Entity> = world
        .get::<Children>(stage)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
    let (scene, sheets, sample, preview, selection, backdrop, size) = {
        let s = world.resource::<Studio>();
        (
            s.scene.scene.clone(),
            s.ui.sheets.clone(),
            s.ui.sample.clone(),
            s.ui.preview,
            s.scene.selection.clone(),
            s.ui.backdrop,
            (s.ui.canvas.w, s.ui.canvas.h),
        )
    };
    spawn_backdrop(world, stage, backdrop, size);
    let Some(scene) = scene else { return };
    let refs: Vec<&ui::StyleSheet> = sheets.iter().map(|s| &s.sheet).collect();
    let (mut styled, problems) = ui_edit::styled(&scene, &refs);
    world
        .resource_mut::<Studio>()
        .bypass_change_detection()
        .ui
        .problems = problems.clone();
    world.resource_mut::<CanvasWorld>().problems = problems;
    // what the game shows with this data, in this state
    let root_id = ui::root_of(&styled).map(|r| r.id.clone());
    for e in &mut styled.entities {
        if let Some(text) = ui_edit::text_of(e).map(str::to_string) {
            let shown = sample.render(&text);
            if shown != text {
                set_text(e, &shown);
            }
        }
        if preview != PreviewState::None && selection.contains(&e.id) {
            show_state(e, preview);
        }
        if Some(&e.id) == root_id.as_ref() {
            full_screen(e);
        }
    }
    // a holder keeps the document above the backdrop
    let holder = world
        .spawn((
            CanvasNode,
            Name::new("ui canvas holder"),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Visibility::default(),
            ChildOf(stage),
        ))
        .id();
    for p in spawn_scene(world, &styled, holder, &SpawnOptions::default()).problems {
        debug!("ui editor: {}: {}", p.0, p.1);
    }
    // every entity under the holder is the canvas's; widgets get their parts
    let mut stack = vec![holder];
    let mut all = Vec::new();
    while let Some(e) = stack.pop() {
        if let Some(k) = world.get::<Children>(e) {
            stack.extend(k.iter());
        }
        all.push(e);
    }
    for e in &all {
        let id = world.get::<SceneEntityId>(*e).map(|i| i.0.clone());
        let mut em = world.entity_mut(*e);
        em.insert(CanvasNode);
        if let Some(id) = id {
            // the viewport's pick index looks at `SceneEntityId`: the canvas keeps its own marker
            em.remove::<SceneEntityId>().insert(CanvasId(id));
        }
    }
    for se in &styled.entities {
        let found = all
            .iter()
            .copied()
            .find(|e| world.get::<CanvasId>(*e).is_some_and(|i| i.0 == se.id));
        if let Some(e) = found {
            decorate(world, e, se);
        }
    }
}

fn spawn_backdrop(world: &mut World, stage: Entity, backdrop: Backdrop, size: (u32, u32)) {
    let color = match backdrop {
        Backdrop::Game => Color::srgb(0.07, 0.08, 0.13),
        Backdrop::Checker => Color::srgb(0.20, 0.20, 0.22),
        Backdrop::Light => Color::srgb(0.9, 0.9, 0.92),
    };
    let base = world
        .spawn((
            CanvasNode,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(color),
            ChildOf(stage),
        ))
        .id();
    if backdrop == Backdrop::Checker {
        // 32 px squares: a grid of lighter cells over the dark ground
        let cell = 32.0;
        let cols = (size.0 as f32 / cell).ceil() as u32;
        let rows = (size.1 as f32 / cell).ceil() as u32;
        for y in 0..rows.min(130) {
            for x in 0..cols.min(130) {
                if (x + y) % 2 == 0 {
                    world.spawn((
                        CanvasNode,
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(x as f32 * cell),
                            top: Val::Px(y as f32 * cell),
                            width: Val::Px(cell),
                            height: Val::Px(cell),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.27, 0.27, 0.3)),
                        ChildOf(base),
                    ));
                }
            }
        }
    }
}

/// The root's own `Node` over the full-screen one (the runtime does the same).
pub(crate) fn full_screen(e: &mut SceneEntity) {
    let base = [
        ("position_type", Value::Ident("Absolute".into())),
        (
            "width",
            Value::Tuple(Some("Percent".into()), vec![Value::Float(100.0)]),
        ),
        (
            "height",
            Value::Tuple(Some("Percent".into()), vec![Value::Float(100.0)]),
        ),
    ];
    match e.components.iter_mut().find(|c| c.ty == "Node") {
        Some(c) => {
            if let Value::Struct(_, fields) = &mut c.value {
                for (k, v) in base {
                    if !fields.iter().any(|(fk, _)| fk == k) {
                        fields.push((k.to_string(), v));
                    }
                }
            }
        }
        None => e.components.push(ComponentData {
            ty: "Node".into(),
            value: Value::Struct(
                None,
                base.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            ),
        }),
    }
}

fn set_text(e: &mut SceneEntity, text: &str) {
    if let Some(c) = e.components.iter_mut().find(|c| c.ty == "Text") {
        c.value = Value::Tuple(None, vec![Value::Str(text.to_string())]);
    }
}

/// Shows `e` in a state: the colours its `UiStates` has for it replace the ones it rests in.
fn show_state(e: &mut SceneEntity, state: PreviewState) {
    let name = state.name();
    let some = |e: &SceneEntity, f: &str| -> Option<Value> {
        match e.component("UiStates")?.value.at(&[f])? {
            Value::Option(Some(v)) => Some((**v).clone()),
            _ => None,
        }
    };
    let bg = some(e, &format!("{name}_bg"));
    let text = some(e, &format!("{name}_text"));
    let mut put = |ty: &str, v: Value| {
        let value = Value::Tuple(None, vec![v]);
        match e.components.iter_mut().find(|c| c.ty == ty) {
            Some(c) => c.value = value,
            None => e.components.push(ComponentData {
                ty: ty.into(),
                value,
            }),
        }
    };
    if let Some(v) = bg {
        put("BackgroundColor", v);
    }
    if let Some(v) = text {
        put("TextColor", v);
    }
}

fn part(left: Val, top: Val, w: Val, h: Val) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left,
        top,
        width: w,
        height: h,
        ..default()
    }
}

fn num(se: &SceneEntity, comp: &str, field: &str, d: f64) -> f64 {
    se.component(comp)
        .and_then(|c| c.value.at(&[field]))
        .and_then(Value::as_f64)
        .unwrap_or(d)
}

fn text_field(se: &SceneEntity, comp: &str, field: &str) -> String {
    se.component(comp)
        .and_then(|c| c.value.at(&[field]))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A widget's parts (the fill of a slider, the mark of a toggle, the rows of a list), as the runtime
/// makes them, drawn for the values the document holds.
fn decorate(world: &mut World, e: Entity, se: &SceneEntity) {
    let ink = world
        .get::<TextColor>(e)
        .map(|c| c.0)
        .unwrap_or(Color::WHITE);
    match ui::kind_of(se) {
        k @ (WidgetKind::Slider | WidgetKind::Progress) => {
            let comp = if k == WidgetKind::Slider {
                "UiSlider"
            } else {
                "UiProgress"
            };
            let (min, max) = if k == WidgetKind::Slider {
                (num(se, comp, "min", 0.0), num(se, comp, "max", 1.0))
            } else {
                (0.0, 1.0)
            };
            let v = num(se, comp, "value", 0.0);
            let frac = if max > min {
                ((v - min) / (max - min)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            world.spawn((
                Name::new("part"),
                CanvasNode,
                part(
                    Val::Px(0.0),
                    Val::Px(0.0),
                    Val::Percent(frac as f32 * 100.0),
                    Val::Percent(100.0),
                ),
                BackgroundColor(ink),
                ChildOf(e),
            ));
        }
        WidgetKind::Toggle => {
            let on = se
                .component("UiToggle")
                .and_then(|c| c.value.at(&["on"]))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut node = part(Val::Auto, Val::Px(6.0), Val::Px(12.0), Val::Px(12.0));
            node.right = Val::Px(6.0);
            world.spawn((
                Name::new("part"),
                CanvasNode,
                node,
                BackgroundColor(if on { ink } else { ink.with_alpha(0.25) }),
                ChildOf(e),
            ));
        }
        WidgetKind::TextInput => {
            let text = text_field(se, "UiTextInput", "text");
            let hint = text_field(se, "UiTextInput", "placeholder");
            let (shown, color) = if text.is_empty() {
                (hint, ink.with_alpha(0.5))
            } else {
                (text, ink)
            };
            world.spawn((
                Name::new("part"),
                CanvasNode,
                Text::new(shown),
                TextColor(color),
                ChildOf(e),
            ));
        }
        WidgetKind::List => {
            let items: Vec<String> = se
                .component("UiList")
                .and_then(|c| c.value.at(&["items"]))
                .and_then(Value::items)
                .map(|l| {
                    l.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            for t in items {
                world.spawn((
                    Name::new("part"),
                    CanvasNode,
                    Text::new(t),
                    TextColor(ink),
                    ChildOf(e),
                ));
            }
        }
        _ => {}
    }
}

/// Reads the boxes the layout gave the drawn widgets.
fn read_boxes(world: &mut World, stage: Entity) {
    let mut q = world.query_filtered::<(
        Entity,
        &CanvasId,
        &ComputedNode,
        &UiGlobalTransform,
        Option<&ChildOf>,
    ), With<CanvasNode>>();
    let rows: Vec<(Entity, String, Rect, Option<Entity>)> = q
        .iter(world)
        .map(|(e, id, n, t, p)| {
            let size = n.size();
            let c = t.translation;
            (
                e,
                id.0.clone(),
                Rect {
                    x: c.x - size.x / 2.0,
                    y: c.y - size.y / 2.0,
                    w: size.x,
                    h: size.y,
                },
                p.map(|p| p.parent()),
            )
        })
        .collect();
    let depth_of = |mut e: Entity| {
        let mut d = 0usize;
        while let Some((_, _, _, Some(p))) = rows.iter().find(|r| r.0 == e) {
            if *p == stage {
                break;
            }
            d += 1;
            e = *p;
            if d > 64 {
                break;
            }
        }
        d
    };
    let mut laid: Vec<Laid> = rows
        .iter()
        .map(|(e, id, rect, _)| Laid {
            id: id.clone(),
            rect: *rect,
            depth: depth_of(*e),
        })
        .collect();
    // the order of the file is the order they are drawn in
    let order: Vec<String> = world
        .resource::<Studio>()
        .scene
        .scene
        .as_ref()
        .map(|s| s.entities.iter().map(|e| e.id.clone()).collect())
        .unwrap_or_default();
    laid.sort_by_key(|l| order.iter().position(|o| *o == l.id).unwrap_or(usize::MAX));
    let mut studio = world.resource_mut::<Studio>();
    let studio = studio.bypass_change_detection();
    if studio.ui.laid != laid {
        studio.ui.laid = laid;
        studio.ui.laid_rev += 1;
    }
}
