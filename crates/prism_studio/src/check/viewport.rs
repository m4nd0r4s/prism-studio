//! The scripted check of the viewport (session S5): the real binary, the real window, the real
//! cameras and the real GPU readback, driven by the same [`ViewportInput`] messages the pointer
//! observers write.
//!
//! What it does: opens a stage scene (a ground, boxes, a sphere, a child, a locked box, a sun and
//! a lamp) in its viewport; checks that everything the viewport made is the editor's and off the
//! game layer; **picks** (the nearest wins, the sky deselects, a locked entity is not picked, the
//! Hierarchy and the viewport share one selection); looks at the **outline** in the image itself;
//! drags the **translate, rotate and scale gizmos** (the document does not change during the drag,
//! one release is one undo step, `Ctrl` snaps, `Esc` cancels, two entities move in one step); uses
//! the **camera** (orbit, pan, fly, zoom, frame); switches **view modes**; opens a second scene in
//! a **tab** and finds the first one's camera and selection when it comes back.

use bevy::camera::visibility::RenderLayers;
use bevy::pbr::wireframe::WireframeConfig;
use bevy::picking::pointer::PointerButton;
use prism_scene::spawn::SceneEntityId;
use prism_studio_core::document::CloseMode;

use super::*;
use crate::scene_model::SceneCmd;
use crate::viewport::camera::EditorCamera;
use crate::viewport::gizmo::{Frame, Space, Tool};
use crate::viewport::model::{FrameWhat, Shading, ViewportCmd};
use crate::viewport::{Mods, Rt, ViewportInput};

/// The first scene of the check.
pub const STAGE: &str = "assets/stage.scene.ron";
/// The second.
pub const YARD: &str = "assets/yard.scene.ron";

fn mesh(shape: &str, color: &str, at: (f32, f32, f32)) -> String {
    format!(
        "\"PrimitiveMesh\": ( shape: {shape}, color: {color} ), \"Transform\": ( translation: ({:?}, {:?}, {:?}) )",
        at.0, at.1, at.2
    )
}

/// The text of the two scenes the check opens.
pub fn fixtures() -> [(&'static str, String); 2] {
    let stage = format!(
        "// The stage of the viewport check.\n(\n    version: 1,\n    role: Level,\n    name: \"Stage\",\n    entities: [\n        ( id: \"ground\", name: \"Ground\", components: {{ \"PrimitiveMesh\": ( shape: Plane(14.0), color: (0.45, 0.47, 0.5) ) }} ),\n        ( id: \"cube_a\", name: \"Cube A\", components: {{ {a} }} ),\n        ( id: \"cube_b\", name: \"Cube B\", components: {{ {b} }} ),\n        ( id: \"crate\", name: \"Crate\", parent: \"cube_b\", components: {{ {c} }} ),\n        ( id: \"ball\", name: \"Ball\", components: {{ {d} }} ),\n        ( id: \"far_box\", name: \"Far Box\", components: {{ {e} }} ),\n        ( id: \"locked_box\", name: \"Locked Box\", locked: true, components: {{ {f} }} ),\n        ( id: \"sun\", name: \"Sun\", components: {{ \"DirectionalLight\": ( shadow_maps_enabled: true ), \"Transform\": ( translation: (3.0, 6.0, 4.0), rotation: Euler(-0.9, 0.5, 0.0) ) }} ),\n        ( id: \"lamp\", name: \"Lamp\", components: {{ \"PointLight\": ( intensity: 700000.0 ), \"Transform\": ( translation: (0.0, 3.0, 2.0) ) }} ),\n    ],\n)\n",
        a = mesh(
            "Cuboid(1.0, 1.0, 1.0)",
            "(0.85, 0.25, 0.2)",
            (-2.0, 0.5, 0.0)
        ),
        b = mesh(
            "Cuboid(1.0, 1.0, 1.0)",
            "(0.25, 0.75, 0.3)",
            (0.0, 0.5, 0.0)
        ),
        c = mesh("Cuboid(0.5, 0.5, 0.5)", "(0.95, 0.8, 0.2)", (0.0, 1.0, 0.0)),
        d = mesh("Sphere(0.6)", "(0.25, 0.4, 0.9)", (2.0, 0.6, 0.0)),
        e = mesh("Cuboid(2.2, 2.2, 2.2)", "(0.6, 0.3, 0.8)", (0.0, 1.1, -3.5)),
        f = mesh(
            "Cuboid(1.0, 1.0, 1.0)",
            "(0.5, 0.5, 0.55)",
            (-4.0, 0.5, 0.0)
        ),
    );
    let yard = format!(
        "(\n    version: 1,\n    role: Level,\n    name: \"Yard\",\n    entities: [\n        ( id: \"tower\", name: \"Tower\", components: {{ {a} }} ),\n        ( id: \"wall\", name: \"Wall\", components: {{ {b} }} ),\n        ( id: \"torch\", name: \"Torch\", components: {{ \"PointLight\": ( intensity: 300000.0 ), \"Transform\": ( translation: (2.0, 3.0, 1.0) ) }} ),\n    ],\n)\n",
        a = mesh("Cuboid(1.0, 4.0, 1.0)", "(0.7, 0.6, 0.5)", (0.0, 2.0, 0.0)),
        b = mesh(
            "Cuboid(6.0, 2.0, 0.3)",
            "(0.5, 0.55, 0.6)",
            (0.0, 1.0, -3.0)
        ),
    );
    [(STAGE, stage), (YARD, yard)]
}

// ---- helpers ------------------------------------------------------------------------------------

pub(super) fn rt(w: &World) -> &Rt {
    w.resource::<Rt>()
}

pub(super) fn entity(w: &World, id: &str) -> Entity {
    *rt(w)
        .by_id
        .get(id)
        .unwrap_or_else(|| panic!("no entity {id}"))
}

fn world_pos(w: &World, id: &str) -> Vec3 {
    crate::viewport::world_affine(w, entity(w, id))
        .translation
        .into()
}

fn local_t(w: &World, id: &str) -> Transform {
    w.get::<Transform>(entity(w, id))
        .copied()
        .unwrap_or_default()
}

/// The pixel of the image where an entity's origin is.
fn px(w: &World, id: &str) -> Vec2 {
    rt(w).view().project(world_pos(w, id)).expect("in front")
}

fn stage_text(w: &World) -> String {
    doc_text(w, STAGE)
}

#[derive(Resource)]
struct SearchInput(Entity);

fn press(w: &mut World, pos: Vec2, button: PointerButton, mods: Mods) {
    w.write_message(ViewportInput::Press { pos, button, mods });
}

fn drag(w: &mut World, pos: Vec2, delta: Vec2, mods: Mods) {
    w.write_message(ViewportInput::Drag { pos, delta, mods });
}

fn release(w: &mut World, pos: Vec2) {
    w.write_message(ViewportInput::Release { pos });
}

const NO: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
};
const ALT: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: true,
};

fn selection(w: &World) -> Vec<String> {
    studio(w).scene.selection.clone()
}

fn sel_is(w: &World, ids: &[&str]) -> bool {
    selection(w) == ids
}

fn undo_label(w: &World) -> Option<String> {
    session(w)
        .docs()
        .get(STAGE)
        .and_then(|d| d.undo_label().map(str::to_string))
}

/// A drag of a gizmo handle as pixels: where it starts and where `along` world units further is.
fn axis_drag(w: &World, id: &str, axis: usize, along: f32) -> (Vec2, Vec2) {
    let view = rt(w).view();
    let o = world_pos(w, id);
    let f = Frame::new(o, Quat::IDENTITY, true, &view);
    let dir = f.axis(axis);
    let at = |t: f32| view.project(o + dir * t).expect("in front");
    (at(f.len * 0.7), at(f.len * 0.7 + along))
}

fn set_cam(w: &mut World, cam: EditorCamera) {
    w.resource_mut::<Rt>().cam = cam;
}

fn stage_cam() -> EditorCamera {
    EditorCamera {
        focus: Vec3::new(0.0, 0.5, 0.0),
        yaw: 0.0,
        pitch: -0.3,
        distance: 11.0,
        ..EditorCamera::default()
    }
}

fn cmd(w: &mut World, c: ViewportCmd) {
    w.write_message(StudioCommand::Viewport(c));
}

fn last_mouse(w: &World) -> Vec2 {
    rt(w).mouse.unwrap_or_default()
}

/// A picture of the viewport's own image (what the cameras drew), saved as `<name>_view.png`: it
/// does not depend on the window being on a screen that is awake.
pub(super) fn view_shot(p: &mut Prog, dir: &Option<PathBuf>, name: &'static str) {
    let dir = dir.clone();
    p.act(10, &format!("view shot {name}"), move |w, _| {
        let Some(dir) = &dir else { return };
        let _ = fs::create_dir_all(dir);
        let path = dir.join(format!("{name}_view.png"));
        let img = w.resource::<Rt>().targets.color.clone();
        w.commands()
            .spawn(Screenshot::image(img))
            .observe(bevy::render::view::screenshot::save_to_disk(path));
        w.flush();
    });
    p.act(8, "after the view shot", |_, _| {});
}

/// What the picture of the viewport holds, read back from the GPU image itself.
#[derive(Resource, Default)]
struct Probe {
    done: bool,
    orange: usize,
    lit: usize,
}

fn probe(w: &mut World) {
    w.insert_resource(Probe::default());
    let img = w.resource::<Rt>().targets.color.clone();
    w.commands().spawn(Screenshot::image(img)).observe(
        |e: On<bevy::render::view::screenshot::ScreenshotCaptured>, mut p: ResMut<Probe>| {
            if let Some(data) = e.image.data.as_ref() {
                for px in data.chunks(4) {
                    let (r, g, b) = (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
                    if r > 150 && r > g + 60 && g > b + 30 {
                        p.orange += 1;
                    }
                    if r + g + b > 90 {
                        p.lit += 1;
                    }
                }
            }
            p.done = true;
        },
    );
    w.flush();
}

fn probed(w: &mut World) -> bool {
    w.get_resource::<Probe>().is_some_and(|p| p.done)
}

/// One click and what must be selected afterwards.
fn pick(p: &mut Prog, what: &'static str, at: fn(&World) -> Vec2, expect: &'static [&'static str]) {
    p.act(3, &format!("click: {what}"), move |w, _| {
        let pos = at(w);
        press(w, pos, PointerButton::Primary, NO);
        release(w, pos);
    });
    p.until(what, 240, move |w| sel_is(w, expect));
    p.act(1, &format!("picked: {what}"), move |w, r| {
        let (ms, frames) = (rt(w).pick.last_ms, rt(w).pick.last_frames);
        r.ok(
            sel_is(w, expect),
            format!(
                "{what}: selection is {expect:?} ({ms:.0} ms, {frames} frames from click to answer)"
            ),
        );
    });
}

#[derive(Resource)]
struct Before(String);

#[derive(Resource)]
struct Orange0(usize);

#[derive(Resource)]
struct CamBefore(EditorCamera);

// ---- the program --------------------------------------------------------------------------------

/// The whole of S5.
pub fn s5(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    // The two scenes are written now, after the asset browser's steps counted what the project has.
    let root = root.to_path_buf();
    p.act(2, "write the scenes", move |_, _| {
        for (rel, text) in fixtures() {
            let _ = fs::write(root.join(rel), text);
        }
    });
    // The stage opens in its viewport.
    p.act(2, "open the stage", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: STAGE.into(),
            line: None,
        });
    });
    p.until("the stage in the viewport", 240, |w| {
        let r = rt(w);
        r.surface && r.built_for.as_ref().is_some_and(|b| b.0 == STAGE) && !r.by_id.is_empty()
    });
    p.act(20, "what the viewport made", |w, r| {
        r.ok(
            studio(w).view.mode == crate::model::ViewMode::Viewport,
            "a scene opens in its viewport",
        );
        let n = rt(w).table.len();
        r.ok(
            n == 8,
            format!("the pick table has an entry per unlocked entity ({n} of 9)"),
        );
        let active = w
            .query_filtered::<&Camera, With<crate::viewport::EditCamera>>()
            .iter(w)
            .all(|c| c.is_active);
        r.ok(
            active,
            "the edit camera draws while the viewport is on screen",
        );
        let pick_off = w
            .get::<Camera>(rt(w).pick_cam)
            .is_some_and(|c| !c.is_active);
        r.ok(
            pick_off,
            "the pick camera is off between clicks (it costs nothing)",
        );
        // Everything the Studio put in the world as content is the editor's and not on layer 0.
        let on_game_layer = w
            .query_filtered::<Option<&RenderLayers>, (With<EditorOwned>, With<Mesh3d>)>()
            .iter(w)
            .filter(|l| l.is_none_or(|l| l.intersects(&RenderLayers::layer(0))))
            .count();
        r.ok(
            on_game_layer == 0,
            format!("pick proxies and outlines are EditorOwned and off the game layer ({on_game_layer} on it)"),
        );
        let proxies = w
            .query_filtered::<(), (With<crate::viewport::pick::PickProxy>, With<EditorOwned>)>()
            .iter(w)
            .count();
        r.ok(
            proxies == 8,
            format!("a proxy per unlocked entity ({proxies})"),
        );
        let scene_on_game_layer = w
            .query_filtered::<Option<&RenderLayers>, With<SceneEntityId>>()
            .iter(w)
            .filter(|l| l.is_none_or(|l| l.intersects(&RenderLayers::layer(0))))
            .count();
        r.ok(
            scene_on_game_layer == 9,
            "the scene's own entities stay on the game layer",
        );
        r.ok(
            rt(w).cam != EditorCamera::default(),
            "a scene shown for the first time is framed",
        );
        set_cam(w, stage_cam());
    });
    p.shot(shots, "viewport_stage");
    view_shot(p, shots, "viewport_stage");

    // ---- picking ------------------------------------------------------------------------------
    pick(
        p,
        "click on Cube B (Far Box is behind it on the same ray)",
        |w| px(w, "cube_b"),
        &["cube_b"],
    );
    pick(p, "click on the Ball", |w| px(w, "ball"), &["ball"]);
    pick(
        p,
        "click on the sky",
        |w| Vec2::new(rt(w).size.x as f32 - 40.0, 30.0),
        &[],
    );
    pick(
        p,
        "click where the Locked Box is (it is not pickable: the ground behind it is)",
        |w| px(w, "locked_box"),
        &["ground"],
    );
    p.act(2, "the Hierarchy selects", |w, _| {
        scmd(
            w,
            SceneCmd::Select {
                id: "cube_a".into(),
                extend: false,
                range: false,
            },
        );
    });
    p.until("the viewport follows the Hierarchy", 10, |w| {
        rt(w).outlines.contains_key(&entity(w, "cube_a")) && rt(w).outlines.len() == 1
    });
    p.act(2, "a click adds with Ctrl", |w, _| {
        let pos = px(w, "ball");
        press(w, pos, PointerButton::Primary, CTRL);
        release(w, pos);
    });
    p.until("two selected", 20, |w| sel_is(w, &["cube_a", "ball"]));
    p.act(2, "the Details follow", |w, r| {
        r.ok(
            studio(w).scene.primary() == Some("ball"),
            "a click in the viewport is the Hierarchy's selection (the ball is the primary)",
        );
    });

    // ---- the outline, read from the picture itself ---------------------------------------------
    p.act(2, "deselect", |w, _| scmd(w, SceneCmd::Deselect));
    p.act(12, "picture without a selection", |w, _| probe(w));
    p.until("probe", 20, probed);
    p.act(1, "no outline", |w, _| {
        let n = w.resource::<Probe>().orange;
        w.insert_resource(Orange0(n));
        select(w, "cube_b");
    });
    p.act(14, "picture with Cube B selected", |w, _| probe(w));
    p.until("probe", 20, probed);
    p.act(1, "an outline", |w, r| {
        let (n, n0) = (w.resource::<Probe>().orange, w.resource::<Orange0>().0);
        r.ok(
            n > n0 + 150,
            format!("selecting a box adds an orange outline to the picture ({n0} orange pixels before, {n} after)"),
        );
        r.ok(
            w.resource::<Probe>().lit > 20_000,
            "the picture is the lit scene, not black",
        );
    });
    p.shot(shots, "viewport_translate");
    view_shot(p, shots, "viewport_translate");

    // ---- the translate gizmo ----------------------------------------------------------------
    p.act(2, "select Cube A", |w, _| {
        select(w, "cube_a");
        cmd(w, ViewportCmd::SetTool(Tool::Translate));
    });
    p.until("cube a selected", 10, |w| sel_is(w, &["cube_a"]));
    p.act(6, "drag the X arrow: the press and two ticks", |w, _| {
        w.insert_resource(Before(stage_text(w)));
        let (start, end) = axis_drag(w, "cube_a", 0, 1.37);
        press(w, start, PointerButton::Primary, NO);
        drag(w, start.lerp(end, 0.5), Vec2::new(10.0, 0.0), NO);
        drag(w, end, Vec2::new(10.0, 0.0), NO);
    });
    p.act(4, "during the drag", |w, r| {
        let t = local_t(w, "cube_a").translation;
        r.ok(
            (t.x - (-2.0 + 1.37)).abs() < 0.03 && t.y == 0.5 && t.z == 0.0,
            format!("the preview moves the entity along X only ({t:?})"),
        );
        r.ok(
            stage_text(w) == w.resource::<Before>().0,
            "the document does not change during the drag (the world is only a preview)",
        );
        r.ok(rt(w).gizmo.is_some(), "a gizmo drag is in progress");
    });
    p.act(1, "release", |w, _| {
        let end = last_mouse(w);
        release(w, end);
    });
    p.until("one commit", 20, |w| {
        stage_text(w) != w.resource::<Before>().0
    });
    p.act(6, "after the release", |w, r| {
        let text = stage_text(w);
        let line = text.lines().find(|l| l.contains("cube_a")).unwrap_or("");
        r.ok(
            text.contains("translation: (-0.63") && text.contains(", 0.5, 0.0)"),
            format!("the release wrote the move (one value changed): {line}"),
        );
        let label = undo_label(w);
        r.ok(
            label.as_deref() == Some("Move Cube A"),
            format!("as one undo step named {label:?}"),
        );
        r.ok(
            (local_t(w, "cube_a").translation.x + 0.63).abs() < 0.01,
            "and the world is spawned again from it",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(6, "one undo", |w, r| {
        r.ok(
            stage_text(w) == w.resource::<Before>().0,
            "one Undo takes the whole drag back, byte for byte",
        );
        r.ok(
            (local_t(w, "cube_a").translation.x + 2.0).abs() < 1e-4,
            "and the world follows it",
        );
    });

    // Snapping: Ctrl flips it for a drag, to the world grid.
    p.act(2, "drag with Ctrl: snapping", |w, _| {
        let (start, end) = axis_drag(w, "cube_a", 0, 1.3);
        press(w, start, PointerButton::Primary, CTRL);
        drag(w, end, Vec2::new(5.0, 0.0), CTRL);
    });
    p.act(4, "snapped preview", |w, r| {
        let x = local_t(w, "cube_a").translation.x;
        r.ok(
            (x + 0.5).abs() < 1e-3,
            format!("with Ctrl the move lands on the 0.5 grid ({x})"),
        );
        let pos = last_mouse(w);
        release(w, pos);
    });
    p.until("snapped commit", 20, |w| {
        stage_text(w).contains("translation: (-0.5, 0.5, 0.0)")
    });
    p.act(2, "snapped, written and undone", |w, r| {
        r.ok(
            true,
            "the snapped value is what the file says: (-0.5, 0.5, 0.0)",
        );
        w.write_message(StudioCommand::Undo);
    });
    // A configurable step.
    p.act(8, "a step of 0.25 with snapping on", |w, _| {
        cmd(w, ViewportCmd::ToggleSnap);
        cmd(w, ViewportCmd::SetSnapTranslate(0.25));
    });
    p.act(6, "drag with the toggle on", |w, _| {
        let (start, end) = axis_drag(w, "cube_a", 0, 1.1);
        press(w, start, PointerButton::Primary, NO);
        drag(w, end, Vec2::new(5.0, 0.0), NO);
    });
    p.act(4, "snapped to the step", |w, r| {
        let x = local_t(w, "cube_a").translation.x;
        r.ok(
            ((x * 4.0) - (x * 4.0).round()).abs() < 1e-3 && x > -2.0,
            format!("the step is configurable: 0.25 gives {x}"),
        );
        let pos = last_mouse(w);
        release(w, pos);
    });
    p.act(10, "back", |w, _| {
        w.write_message(StudioCommand::Undo);
        cmd(w, ViewportCmd::ToggleSnap);
        cmd(w, ViewportCmd::SetSnapTranslate(0.5));
    });

    // Esc cancels.
    p.act(8, "start a drag and cancel it", |w, _| {
        w.insert_resource(Before(stage_text(w)));
        let (start, end) = axis_drag(w, "cube_a", 0, 2.0);
        press(w, start, PointerButton::Primary, NO);
        drag(w, end, Vec2::new(20.0, 0.0), NO);
    });
    p.act(4, "Esc", |w, r| {
        r.ok(
            local_t(w, "cube_a").translation.x > -1.0,
            "the preview moved",
        );
        chord(w, &[], KeyCode::Escape, true);
    });
    p.act(1, "release Esc", |w, _| {
        chord(w, &[], KeyCode::Escape, false)
    });
    p.act(6, "cancelled", |w, r| {
        r.ok(
            (local_t(w, "cube_a").translation.x + 2.0).abs() < 1e-4 && rt(w).gizmo.is_none(),
            "Esc puts the preview back and ends the drag",
        );
        let pos = last_mouse(w);
        release(w, pos);
    });
    p.act(8, "nothing was written", |w, r| {
        r.ok(
            stage_text(w) == w.resource::<Before>().0,
            "and writes nothing (the document is as it was, no undo step)",
        );
    });

    // Two entities in one step.
    p.act(2, "select two and drag", |w, _| {
        select(w, "cube_a");
        scmd(
            w,
            SceneCmd::Select {
                id: "cube_b".into(),
                extend: true,
                range: false,
            },
        );
    });
    p.until("both selected", 10, |w| sel_is(w, &["cube_a", "cube_b"]));
    p.act(6, "drag the pair along X", |w, _| {
        w.insert_resource(Before(stage_text(w)));
        let view = rt(w).view();
        let mid = (world_pos(w, "cube_a") + world_pos(w, "cube_b")) * 0.5;
        let f = Frame::new(mid, Quat::IDENTITY, true, &view);
        let at = |t: f32| view.project(mid + Vec3::X * t).expect("in front");
        let (start, end) = (at(f.len * 0.7), at(f.len * 0.7 + 1.0));
        press(w, start, PointerButton::Primary, NO);
        drag(w, end, Vec2::new(5.0, 0.0), NO);
        release(w, end);
    });
    p.until("pair committed", 20, |w| {
        stage_text(w) != w.resource::<Before>().0
    });
    p.act(6, "the pair", |w, r| {
        let label = undo_label(w);
        r.ok(
            label.as_deref() == Some("Move 2 entities"),
            format!("two entities are one undo step ({label:?})"),
        );
        let (a, b) = (
            local_t(w, "cube_a").translation.x,
            local_t(w, "cube_b").translation.x,
        );
        r.ok(
            (a + 1.0).abs() < 0.03 && (b - 1.0).abs() < 0.03,
            format!("both moved by the same amount ({a:.2}, {b:.2})"),
        );
        r.ok(
            local_t(w, "crate").translation == Vec3::new(0.0, 1.0, 0.0),
            "and the child went with its parent, untouched",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "the pair undone", |w, r| {
        r.ok(
            stage_text(w) == w.resource::<Before>().0,
            "one Undo takes both back",
        );
    });

    // ---- rotate and scale --------------------------------------------------------------------
    p.act(2, "rotate the Ball", |w, _| {
        select(w, "ball");
        cmd(w, ViewportCmd::SetTool(Tool::Rotate));
        w.insert_resource(Before(stage_text(w)));
    });
    p.until("ball selected", 10, |w| sel_is(w, &["ball"]));
    p.act(8, "drag the Y ring", |w, _| {
        let view = rt(w).view();
        let o = world_pos(w, "ball");
        let f = Frame::new(o, Quat::IDENTITY, true, &view);
        // A point of the Y ring that no other ring passes through (45 degrees round), and
        // where the ring runs from there.
        let r = f.len * 0.9;
        let a = std::f32::consts::FRAC_PI_4;
        let rel = Vec3::new(r * a.sin(), 0.0, r * a.cos());
        let tangent = Vec3::Y.cross(rel).normalize();
        let start = view.project(o + rel).expect("in front");
        let end = view
            .project(o + rel + tangent * r * 0.45)
            .expect("in front");
        press(w, start, PointerButton::Primary, NO);
        drag(w, end, Vec2::new(30.0, 0.0), NO);
    });
    p.act(4, "rotating", |w, r| {
        let (_, y, _) = local_t(w, "ball").rotation.to_euler(EulerRot::XYZ);
        r.ok(
            y.abs() > 0.15,
            format!("the preview turns the ball about Y ({y:.2} rad)"),
        );
        let pos = last_mouse(w);
        release(w, pos);
    });
    p.until("rotation committed", 20, |w| {
        stage_text(w) != w.resource::<Before>().0
    });
    p.act(6, "rotation written", |w, r| {
        let text = stage_text(w);
        let line = text.lines().find(|l| l.contains("\"ball\"")).unwrap_or("");
        r.ok(
            line.contains("rotation: Euler("),
            format!("the rotation is in the file: {line}"),
        );
        let label = undo_label(w);
        r.ok(
            label.as_deref() == Some("Rotate Ball"),
            format!("one step named {label:?}"),
        );
    });
    p.shot(shots, "viewport_rotate");
    view_shot(p, shots, "viewport_rotate");
    p.act(2, "undo, then the Scale tool", |w, _| {
        w.write_message(StudioCommand::Undo);
        cmd(w, ViewportCmd::SetTool(Tool::Scale));
    });
    p.act(8, "scale Cube B from its centre", |w, r| {
        r.ok(
            stage_text(w) == w.resource::<Before>().0,
            "the rotation was undone",
        );
        select(w, "cube_b");
    });
    p.act(8, "drag the centre", |w, _| {
        let o = px(w, "cube_b");
        press(w, o, PointerButton::Primary, NO);
        drag(w, o + Vec2::new(70.0, 0.0), Vec2::new(70.0, 0.0), NO);
    });
    p.act(4, "scaling", |w, r| {
        let s = local_t(w, "cube_b").scale;
        r.ok(
            s.x > 1.2 && s.x == s.y && s.y == s.z,
            format!("the centre scales all three together ({s:?})"),
        );
        let pos = last_mouse(w);
        release(w, pos);
    });
    p.until("scale committed", 20, |w| {
        stage_text(w) != w.resource::<Before>().0
    });
    p.act(6, "scale written", |w, r| {
        let text = stage_text(w);
        let line = text
            .lines()
            .find(|l| l.contains("\"cube_b\""))
            .unwrap_or("");
        r.ok(
            line.contains("scale: ("),
            format!("the scale is in the file: {line}"),
        );
        let label = undo_label(w);
        r.ok(
            label.as_deref() == Some("Scale Cube B"),
            format!("one step named {label:?}"),
        );
        w.write_message(StudioCommand::Undo);
        cmd(w, ViewportCmd::SetTool(Tool::Translate));
        cmd(w, ViewportCmd::SetSpace(Space::Local));
    });
    p.act(
        8,
        "undone; the Local frame follows the selection",
        |w, r| {
            r.ok(
                stage_text(w) == w.resource::<Before>().0,
                "the scale was undone",
            );
            let frame = crate::viewport::selection_frame_for_check(w);
            r.ok(
                frame.is_some_and(|f| !f.world),
                "Local space gives a frame along the selection's own axes",
            );
            cmd(w, ViewportCmd::SetSpace(Space::World));
        },
    );

    // ---- the camera ---------------------------------------------------------------------------
    p.act(4, "orbit with Alt + left", |w, _| {
        set_cam(w, stage_cam());
        w.insert_resource(CamBefore(rt(w).cam));
        let at = Vec2::new(300.0, 300.0);
        press(w, at, PointerButton::Primary, ALT);
        drag(w, at + Vec2::new(60.0, 20.0), Vec2::new(60.0, 20.0), ALT);
        release(w, at + Vec2::new(60.0, 20.0));
    });
    p.act(4, "orbited", |w, r| {
        let (c0, c1) = (w.resource::<CamBefore>().0, rt(w).cam);
        r.ok(
            c1.yaw != c0.yaw && c1.focus == c0.focus && (c1.distance - c0.distance).abs() < 1e-4,
            "Alt + left drag turns the camera around its focus",
        );
        set_cam(w, stage_cam());
        let at = Vec2::new(300.0, 300.0);
        press(w, at, PointerButton::Middle, NO);
        drag(w, at + Vec2::new(80.0, 0.0), Vec2::new(80.0, 0.0), NO);
        release(w, at + Vec2::new(80.0, 0.0));
    });
    p.act(4, "panned", |w, r| {
        let c = rt(w).cam;
        r.ok(
            c.focus.x.abs() > 0.1 && c.yaw == 0.0,
            "the middle button pans (the focus moves, the angles do not)",
        );
        set_cam(w, stage_cam());
        press(w, Vec2::new(300.0, 300.0), PointerButton::Secondary, NO);
    });
    p.act(2, "fly forward", |w, r| {
        r.ok(
            rt(w).nav == Some(crate::viewport::Nav::Look),
            "the right button looks around",
        );
        w.insert_resource(CamBefore(rt(w).cam));
        chord(w, &[], KeyCode::KeyW, true);
    });
    p.act(20, "stop flying", |w, r| {
        let (c0, c1) = (w.resource::<CamBefore>().0, rt(w).cam);
        r.ok(
            c1.eye().distance(c0.eye()) > 0.5 && c1.yaw == c0.yaw,
            format!(
                "W flies along the view while the right button is down ({:.1} units)",
                c1.eye().distance(c0.eye())
            ),
        );
        chord(w, &[], KeyCode::KeyW, false);
        release(w, Vec2::new(300.0, 300.0));
    });
    // ---- a text field had the focus: the viewport's keys are still the viewport's ---------------
    p.act(3, "the Hierarchy search has the focus", |w, r| {
        set_cam(w, stage_cam());
        let input = {
            let mut q = w.query_filtered::<
                &bevy_prism::inspector::widgets::kit::search::SearchField,
                With<crate::scene_ui::HSearch>,
            >();
            q.iter(w).next().map(|f| f.input)
        };
        let Some(input) = input else {
            r.ok(false, "the Hierarchy has a search field");
            return;
        };
        if let Some(mut e) = w.get_mut::<EditableText>(input) {
            e.editor_mut().set_text("pal");
        }
        w.resource_mut::<bevy::input_focus::InputFocus>()
            .set(input, bevy::input_focus::FocusCause::Navigated);
        w.insert_resource(SearchInput(input));
    });
    p.act(3, "the right button goes down in the viewport", |w, r| {
        let input = w.resource::<SearchInput>().0;
        r.ok(
            w.resource::<bevy::input_focus::InputFocus>().get() == Some(input),
            "the search field has the focus",
        );
        press(w, Vec2::new(300.0, 300.0), PointerButton::Secondary, NO);
    });
    p.act(2, "fly with W", |w, r| {
        r.ok(
            w.resource::<bevy::input_focus::InputFocus>()
                .get()
                .is_none(),
            "a press in the viewport takes the focus from the field",
        );
        w.insert_resource(CamBefore(rt(w).cam));
        chord(w, &[], KeyCode::KeyW, true);
    });
    p.act(20, "the camera flew, the field did not change", |w, r| {
        let (c0, c1) = (w.resource::<CamBefore>().0, rt(w).cam);
        r.ok(
            c1.eye().distance(c0.eye()) > 0.5,
            format!(
                "W flies after the Hierarchy search had the focus ({:.1} units)",
                c1.eye().distance(c0.eye())
            ),
        );
        let input = w.resource::<SearchInput>().0;
        let text = w.get::<EditableText>(input).map(|e| e.value().to_string());
        r.ok(
            text.as_deref() == Some("pal"),
            format!("and the search text is as it was ({text:?})"),
        );
        chord(w, &[], KeyCode::KeyW, false);
        release(w, Vec2::new(300.0, 300.0));
    });
    p.act(
        3,
        "the field again, then a left press in the viewport",
        |w, _| {
            let input = w.resource::<SearchInput>().0;
            w.resource_mut::<bevy::input_focus::InputFocus>()
                .set(input, bevy::input_focus::FocusCause::Navigated);
            press(w, Vec2::new(300.0, 300.0), PointerButton::Primary, NO);
            release(w, Vec2::new(300.0, 300.0));
        },
    );
    for (key, tool) in [
        (KeyCode::KeyE, Tool::Rotate),
        (KeyCode::KeyR, Tool::Scale),
        (KeyCode::KeyW, Tool::Translate),
    ] {
        p.act(2, "a tool key", move |w, _| chord(w, &[], key, true));
        p.act(3, "the tool changed", move |w, r| {
            chord(w, &[], key, false);
            r.ok(
                w.resource::<Studio>().viewport.tool == tool,
                format!("{key:?} picks {tool:?} after a click in the viewport"),
            );
        });
    }
    p.act(2, "select the ball for F", |w, _| {
        set_cam(w, stage_cam());
        w.insert_resource(CamBefore(rt(w).cam));
        select(w, "ball");
    });
    p.until("the ball is selected for F", 10, |w| sel_is(w, &["ball"]));
    p.act(2, "press F", |w, _| chord(w, &[], KeyCode::KeyF, true));
    p.act(20, "F framed it", |w, r| {
        chord(w, &[], KeyCode::KeyF, false);
        let (c0, c1) = (w.resource::<CamBefore>().0, rt(w).cam);
        r.ok(
            c1.focus != c0.focus || (c1.distance - c0.distance).abs() > 1e-3,
            "F frames the selection after a click in the viewport",
        );
        let input = w.resource::<SearchInput>().0;
        let text = w.get::<EditableText>(input).map(|e| e.value().to_string());
        r.ok(
            text.as_deref() == Some("pal"),
            format!("none of those keys was typed into the field ({text:?})"),
        );
        set_cam(w, stage_cam());
    });
    p.act(4, "scroll to zoom", |w, _| {
        set_cam(w, stage_cam());
        w.write_message(ViewportInput::Scroll {
            pos: Vec2::new(300.0, 250.0),
            amount: 3.0,
        });
    });
    p.act(4, "zoomed", |w, r| {
        let d = rt(w).cam.distance;
        r.ok(d < 9.0, format!("scroll zooms in ({d:.1} from 11)"));
        select(w, "ball");
    });
    p.until("ball selected", 10, |w| sel_is(w, &["ball"]));
    p.act(2, "F frames the selection", |w, _| {
        cmd(w, ViewportCmd::Frame(FrameWhat::Selection));
    });
    p.act(8, "framed", |w, r| {
        let c = rt(w).cam;
        let ball = world_pos(w, "ball");
        r.ok(
            c.focus.distance(ball) < 0.2 && c.distance < 6.0,
            format!(
                "Frame puts the ball in the middle and near ({:?}, {:.1})",
                c.focus, c.distance
            ),
        );
    });
    p.shot(shots, "viewport_frame_ball");
    view_shot(p, shots, "viewport_frame_ball");

    // ---- view modes ---------------------------------------------------------------------------
    p.act(2, "set the stage camera again, then Unlit", |w, _| {
        set_cam(w, stage_cam());
        select(w, "cube_b");
        cmd(w, ViewportCmd::SetShading(Shading::Unlit));
    });
    p.act(10, "unlit", |w, r| {
        let sun = entity(w, "sun");
        r.ok(
            matches!(w.get::<Visibility>(sun), Some(Visibility::Hidden)),
            "Unlit turns the scene's lights off in the Edit World",
        );
    });
    p.shot(shots, "viewport_unlit");
    view_shot(p, shots, "viewport_unlit");
    p.act(2, "Wireframe", |w, _| {
        cmd(w, ViewportCmd::SetShading(Shading::Wireframe))
    });
    p.act(10, "wireframe", |w, r| {
        r.ok(
            w.resource::<WireframeConfig>().global,
            "Wire draws the triangle edges",
        );
    });
    p.shot(shots, "viewport_wire");
    view_shot(p, shots, "viewport_wire");
    p.act(2, "back to Lit", |w, _| {
        cmd(w, ViewportCmd::SetShading(Shading::Lit))
    });
    p.until("lit again", 10, |w| {
        !matches!(
            w.get::<Visibility>(entity(w, "sun")),
            Some(Visibility::Hidden)
        )
    });
    p.act(4, "lit", |w, r| {
        r.ok(
            !w.resource::<WireframeConfig>().global,
            "Lit takes the wire off",
        );
        r.ok(true, "and the scene's lights are back as the document says");
        let table_ok = rt(w).by_id.values().all(|e| w.get_entity(*e).is_ok());
        r.ok(
            table_ok && rt(w).outlines.len() == 1,
            "the entity table, the proxies and the outline follow a forced respawn",
        );
    });

    // ---- scene tabs ---------------------------------------------------------------------------
    p.act(2, "remember the stage", |w, _| {
        set_cam(
            w,
            EditorCamera {
                yaw: 0.9,
                pitch: -0.5,
                distance: 14.0,
                ..stage_cam()
            },
        );
        select(w, "ball");
        let c = rt(w).cam;
        w.insert_resource(CamBefore(c));
    });
    p.until("ball selected", 10, |w| sel_is(w, &["ball"]));
    p.act(4, "open the yard", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: YARD.into(),
            line: None,
        });
    });
    p.until("the yard in the viewport", 60, |w| {
        rt(w).built_for.as_ref().is_some_and(|b| b.0 == YARD) && !rt(w).by_id.is_empty()
    });
    p.act(14, "the yard", |w, r| {
        let mut ids: Vec<String> = w
            .query::<&SceneEntityId>()
            .iter(w)
            .map(|i| i.0.clone())
            .collect();
        ids.sort();
        r.ok(
            ids == ["torch", "tower", "wall"],
            format!("the world holds the yard and only the yard ({ids:?})"),
        );
        r.ok(selection(w).is_empty(), "the yard starts with no selection");
        r.ok(
            rt(w).cams.contains_key(STAGE),
            "the stage's camera was kept when its tab was left",
        );
        select(w, "tower");
    });
    p.shot(shots, "viewport_tabs");
    view_shot(p, shots, "viewport_tabs");
    p.act(4, "back to the stage tab", |w, _| {
        w.write_message(StudioCommand::ActivateDocument(STAGE.into()));
    });
    p.until("the stage again", 60, |w| {
        rt(w).built_for.as_ref().is_some_and(|b| b.0 == STAGE) && !rt(w).by_id.is_empty()
    });
    p.act(10, "the stage is as it was", |w, r| {
        let (c0, c1) = (w.resource::<CamBefore>().0, rt(w).cam);
        r.ok(c0 == c1, "switching back gives the stage its camera back");
        r.ok(sel_is(w, &["ball"]), "and its selection");
        let n = w.query::<&SceneEntityId>().iter(w).count();
        r.ok(n == 9, format!("and its entities ({n})"));
        w.write_message(StudioCommand::ActivateDocument(YARD.into()));
    });
    p.until("the yard again", 60, |w| {
        rt(w).built_for.as_ref().is_some_and(|b| b.0 == YARD) && !rt(w).by_id.is_empty()
    });
    p.act(8, "the yard keeps its selection", |w, r| {
        r.ok(sel_is(w, &["tower"]), "each tab keeps its own selection");
    });

    // ---- tidy: close the two scenes without leaving a prompt behind ---------------------------
    p.act(2, "close the scenes", |w, _| {
        let mut s = w.resource_mut::<Studio>();
        if let Some(sess) = s.session.as_mut() {
            for rel in [STAGE, YARD] {
                let _ = sess.docs_mut().close(rel, CloseMode::Discard);
            }
        }
        s.settle_view_mode();
        s.revs.bar += 1;
        s.revs.doc += 1;
    });
    p.act(8, "closed", |_, _| {});
}

// ---- the budget run ---------------------------------------------------------------------------

/// A scene of `n` boxes in a grid and a sun (`PRISM_STUDIO_VIEWPORT_BUDGET=1`).
pub fn big_scene(n: usize) -> String {
    use std::fmt::Write as _;
    let mut t =
        String::from("(\n    version: 1,\n    role: Level,\n    name: \"Big\",\n    entities: [\n");
    for i in 0..n {
        let (x, z) = ((i % 50) as f32 * 1.2 - 30.0, -((i / 50) as f32) * 1.2);
        let c = (i % 7) as f32 / 7.0;
        let _ = writeln!(
            t,
            "        ( id: \"e{i}\", name: \"Box {i}\", components: {{ \"PrimitiveMesh\": ( shape: Cuboid(0.8, 0.4, 0.8), color: ({:.2}, {:.2}, 0.6) ), \"Transform\": ( translation: ({x:?}, 0.2, {z:?}) ) }} ),",
            0.3 + 0.6 * c,
            0.9 - 0.6 * c
        );
    }
    t.push_str("        ( id: \"sun\", name: \"Sun\", components: { \"DirectionalLight\": ( shadow_maps_enabled: true ), \"Transform\": ( rotation: Euler(-0.9, 0.5, 0.0) ) } ),\n    ],\n)\n");
    t
}

pub const BIG: &str = "assets/big.scene.ron";

#[derive(Resource, Default)]
struct Samples(Vec<f32>);

#[derive(Resource, Default)]
struct Latencies(Vec<f32>);

fn stats(v: &[f32]) -> (f32, f32, f32, f32) {
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    let mean = s.iter().sum::<f32>() / s.len().max(1) as f32;
    let at = |q: f32| s[((s.len() as f32 - 1.0) * q) as usize];
    (mean, at(0.5), at(0.95), *s.last().unwrap_or(&0.0))
}

/// The budget program: the 2,000-entity scene in the viewport; frame time with the camera still
/// and orbiting, click to select, the preview of a drag and the time of its commit.
pub fn budget(root: &Path) -> Vec<Step> {
    let mut p = Prog(Vec::new());
    let root = root.to_path_buf();
    p.until("the hub", 120, |w| {
        studio(w).revs.hub > 0 && !studio(w).is_open()
    });
    {
        let root = root.clone();
        p.act(4, "open the project", move |w, _| {
            w.write_message(StudioCommand::OpenProject(root.clone()));
        });
    }
    p.until("the project", 120, |w| studio(w).is_open());
    p.act(10, "open the big scene", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: BIG.into(),
            line: None,
        });
        w.insert_resource(Samples::default());
        w.insert_resource(Latencies::default());
        let mut q = w.query::<&mut Window>();
        for mut win in q.iter_mut(w) {
            win.present_mode = bevy::window::PresentMode::AutoNoVsync;
        }
    });
    p.until("2,001 entities in the viewport", 600, |w| {
        rt(w).surface && rt(w).by_id.len() == 2001 && rt(w).pick.warm == 0
    });
    p.act(120, "settled", |_, _| {});
    p.until("240 frames with the camera still", 120, |w| {
        let dt = w.resource::<Time>().delta_secs() * 1000.0;
        let mut s = w.resource_mut::<Samples>();
        s.0.push(dt);
        s.0.len() >= 240
    });
    p.act(1, "report still", |w, r| {
        let (mean, med, p95, max) = stats(&w.resource::<Samples>().0);
        println!("VIEWPORT_BUDGET frame time, 2,000 boxes + sun, camera still: mean {mean:.1} ms, median {med:.1}, p95 {p95:.1}, max {max:.1} ({:.0} fps mean)", 1000.0 / mean);
        r.ok(true, "measured the still frame time");
        w.insert_resource(Samples::default());
    });
    p.until("240 frames orbiting", 120, |w| {
        w.resource_mut::<Rt>().cam.orbit(3.0, 0.0);
        let dt = w.resource::<Time>().delta_secs() * 1000.0;
        let mut s = w.resource_mut::<Samples>();
        s.0.push(dt);
        s.0.len() >= 240
    });
    p.act(1, "report orbit", |w, r| {
        let (mean, med, p95, max) = stats(&w.resource::<Samples>().0);
        println!("VIEWPORT_BUDGET frame time, camera orbiting: mean {mean:.1} ms, median {med:.1}, p95 {p95:.1}, max {max:.1}");
        let (size, scale) = (rt(w).size, rt(w).scale);
        println!("VIEWPORT_BUDGET viewport image {}x{} px (display scale {scale})", size.x, size.y);
        r.ok(true, "measured the orbiting frame time");
    });
    // Ten clicks on different boxes.
    for k in 0..10usize {
        p.act(4, "click a box", move |w, _| {
            let id = format!("e{}", 37 + k * 173);
            w.insert_resource(Want(id.clone()));
            let pos = px(w, &id);
            press(w, pos, PointerButton::Primary, NO);
            release(w, pos);
        });
        p.until("selected", 60, |w| {
            let want = w.resource::<Want>().0.clone();
            selection(w) == [want]
        });
        p.act(1, "note", |w, _| {
            let ms = rt(w).pick.last_ms;
            w.resource_mut::<Latencies>().0.push(ms);
        });
    }
    p.act(1, "report picks", |w, r| {
        let (mean, med, _, max) = stats(&w.resource::<Latencies>().0);
        println!("VIEWPORT_BUDGET click to select (pick answered, 10 clicks): mean {mean:.0} ms, median {med:.0}, max {max:.0}");
        r.ok(true, "measured click to select");
    });
    // A drag of one box: ticks cost nothing in the document, the commit is one edit.
    p.act(4, "drag a box", |w, _| {
        let id = "e400";
        select(w, id);
    });
    p.until("e400 selected", 30, |w| sel_is(w, &["e400"]));
    p.act(6, "start", |w, _| {
        let (start, end) = axis_drag(w, "e400", 0, 3.0);
        w.insert_resource(DragEnd(end));
        w.insert_resource(Before(doc_text(w, BIG)));
        press(w, start, PointerButton::Primary, NO);
        w.insert_resource(Samples::default());
        w.insert_resource(Marks(Instant::now(), None));
    });
    p.until("60 drag ticks", 60, |w| {
        let end = w.resource::<DragEnd>().0;
        let start = last_mouse(w);
        drag(
            w,
            start.lerp(end, 0.05) + Vec2::new(1.0, 0.0),
            Vec2::ONE,
            NO,
        );
        let dt = w.resource::<Time>().delta_secs() * 1000.0;
        let mut s = w.resource_mut::<Samples>();
        s.0.push(dt);
        s.0.len() >= 60
    });
    p.act(1, "release and time the commit", |w, _| {
        let end = last_mouse(w);
        w.resource_mut::<Marks>().0 = Instant::now();
        release(w, end);
    });
    p.until("committed and spawned again", 60, |w| {
        let changed = doc_text(w, BIG) != w.resource::<Before>().0;
        let m = w.resource::<Marks>().0;
        if changed && w.resource::<Marks>().1.is_none() {
            w.resource_mut::<Marks>().1 = Some(m.elapsed().as_secs_f32() * 1000.0);
        }
        changed
            && rt(w).gizmo.is_none()
            && studio(w)
                .scene
                .spawned_at
                .as_ref()
                .is_some_and(|s| s.1 == session(w).docs().get(BIG).map_or(0, |d| d.revision()))
    });
    p.act(1, "report drag", |w, r| {
        let (mean, _, p95, max) = stats(&w.resource::<Samples>().0);
        let commit = w.resource::<Marks>().0.elapsed().as_secs_f32() * 1000.0;
        let written = w.resource::<Marks>().1.unwrap_or(0.0);
        println!("VIEWPORT_BUDGET drag ticks (preview only, document untouched): frame mean {mean:.1} ms, p95 {p95:.1}, max {max:.1}");
        println!("VIEWPORT_BUDGET commit on release: document written after {written:.0} ms, scene spawned again after {commit:.0} ms");
        r.ok(true, "measured the drag");
    });
    p.act(10, "done", |_, _| {});
    p.0
}

#[derive(Resource)]
struct Want(String);
#[derive(Resource)]
struct DragEnd(Vec2);
#[derive(Resource)]
struct Marks(Instant, Option<f32>);
