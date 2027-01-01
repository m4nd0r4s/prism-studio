//! The scripted check of the **2D edit mode** (bead prism-studio-1o2): a scene whose camera is a
//! `Camera2d` opens in 2D; the 3D-only chrome (the axis-view gizmo, the Persp/Ortho menu) is hidden;
//! a selected sprite is outlined by a rect from its size, anchor and transform (sprites have no
//! mesh hull); a press on a sprite and a drag moves it in XY as one undo step; Save writes the
//! move to disk; Undo takes it back and the world follows.
//!
//! `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=edit2d` runs it on the fixture project
//! (`PRISM_STUDIO_SHOTS=<dir>` adds pictures of the viewport's image).

use bevy::ecs::system::SystemState;
use bevy::picking::pointer::PointerButton;
use bevy::sprite::{Anchor, Sprite};
use prism_scene::spawn::SceneEntityId;

use super::viewport::{entity, rt, view_shot};
use super::*;
use crate::scene_model::SceneCmd;
use crate::viewport::ui::ThreeDOnly;
use crate::viewport::view2d::{self, EditMode};
use crate::viewport::{Mods, ViewportInput};

/// The scene of the check.
pub const FLAT: &str = "assets/flat.scene.ron";

const SCENE: &str = "// The 2D edit mode check: a Camera2d and two sprites.\n(\n    version: 1,\n    role: Level,\n    name: \"Flat\",\n    entities: [\n        ( id: \"camera\", name: \"Camera\", components: { \"Camera2d\": (), \"Transform\": ( translation: (0.0, 0.0, 0.0) ) } ),\n        ( id: \"hero\", name: \"Hero\", components: { \"Sprite\": ( color: Srgba(( red: 0.9, green: 0.3, blue: 0.2, alpha: 1.0 )), custom_size: Some((40.0, 20.0)) ), \"Transform\": ( translation: (-60.0, 10.0, 1.0) ) } ),\n        ( id: \"tower\", name: \"Tower\", components: { \"Sprite\": ( color: Srgba(( red: 0.2, green: 0.5, blue: 0.9, alpha: 1.0 )), custom_size: Some((20.0, 60.0)) ), \"Transform\": ( translation: (80.0, 0.0, 0.0), scale: (2.0, 1.0, 1.0) ) } ),\n    ],\n)\n";

const NO: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
};

#[derive(Resource)]
struct Before(String);

fn text(w: &World) -> String {
    doc_text(w, FLAT)
}

fn local_x(w: &World, id: &str) -> f32 {
    w.get::<Transform>(entity(w, id))
        .map_or(f32::NAN, |t| t.translation.x)
}

/// The image pixel of a world point.
fn px(w: &World, p: Vec3) -> Vec2 {
    rt(w).view().project(p).expect("in view")
}

/// The outlines the viewport draws for the selection: `(corners)` per sprite.
#[allow(clippy::type_complexity)]
fn outlines(w: &mut World) -> Vec<[Vec3; 4]> {
    let sel = studio(w).scene.selection.clone();
    let shown = rt(w).by_id.clone();
    let mut st: SystemState<(
        Query<(Entity, &Sprite, Option<&Anchor>, Option<&InheritedVisibility>)>,
        Query<(&Transform, Option<&ChildOf>, Option<&SceneEntityId>)>,
        Res<Assets<Image>>,
        Res<Assets<TextureAtlasLayout>>,
    )> = SystemState::new(w);
    let Ok((sprites, chain, images, atlases)) = st.get(w) else {
        return Vec::new();
    };
    view2d::selected_sprites(&sel, &shown, &sprites, &chain, &images, &atlases)
        .into_iter()
        .map(|(_, a, r)| view2d::rect_corners(a, r))
        .collect()
}

fn near(a: Vec3, b: Vec3) -> bool {
    a.truncate().distance(b.truncate()) < 0.01
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let disk = root.join(FLAT);
    {
        let disk = disk.clone();
        p.act(2, "edit2d: write the scene", move |_, _| {
            let _ = fs::write(&disk, SCENE);
        });
    }
    p.act(2, "edit2d: open it", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: FLAT.into(),
            line: None,
        });
    });
    p.until("edit2d: the scene in the viewport", 240, |w| {
        let r = rt(w);
        r.surface
            && r.built_for.as_ref().is_some_and(|b| b.0 == FLAT)
            && r.by_id.contains_key("hero")
    });
    p.act(10, "edit2d: the mode and the chrome", |w, r| {
        r.ok(
            rt(w).mode == EditMode::TwoD,
            "a scene with only a Camera2d is edited in 2D",
        );
        let chrome: Vec<Display> = w
            .query_filtered::<&Node, With<ThreeDOnly>>()
            .iter(w)
            .map(|n| n.display)
            .collect();
        r.ok(
            chrome.len() >= 2 && chrome.iter().all(|d| *d == Display::None),
            format!("the axis gizmo and the Persp/Ortho menu are hidden in 2D ({chrome:?})"),
        );
        r.ok(
            rt(w).cam.orthographic,
            "the 2D view is orthographic",
        );
    });

    // The outline: a rect from the sprite's size and transform.
    p.act(3, "edit2d: select the tower", |w, _| {
        w.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: "tower".into(),
            extend: false,
            range: false,
        }));
    });
    p.act(6, "edit2d: the tower's outline", |w, r| {
        let o = outlines(w);
        // 20 x 60 around (80, 0), scaled 2 in X: x 60..100, y -30..30
        let ok = o.len() == 1
            && near(o[0][0], Vec3::new(60.0, -30.0, 0.0))
            && near(o[0][2], Vec3::new(100.0, 30.0, 0.0));
        r.ok(
            ok,
            format!("the selected sprite is outlined by its scaled rect ({o:?})"),
        );
    });
    view_shot(p, shots, "edit2d_outline");

    // Drag to move: a press on the hero selects it and the drag moves it in XY.
    p.act(2, "edit2d: press on the hero and drag", |w, _| {
        let before = text(w);
        w.insert_resource(Before(before));
        let at = px(w, Vec3::new(-60.0, 10.0, 1.0));
        w.write_message(ViewportInput::Press {
            pos: at,
            button: PointerButton::Primary,
            mods: NO,
        });
    });
    p.act(3, "edit2d: drag", |w, _| {
        let at = px(w, Vec3::new(-60.0, 10.0, 1.0));
        let to = px(w, Vec3::new(-20.0, 10.0, 1.0));
        w.write_message(ViewportInput::Drag {
            pos: at.lerp(to, 0.5),
            delta: (to - at) * 0.5,
            mods: NO,
        });
        w.write_message(ViewportInput::Drag {
            pos: to,
            delta: (to - at) * 0.5,
            mods: NO,
        });
    });
    p.act(3, "edit2d: during the drag", |w, r| {
        r.ok(
            studio(w).scene.selection == ["hero"],
            "the press on the hero selected it",
        );
        r.ok(
            text(w) == w.resource::<Before>().0,
            "the document does not change during the drag",
        );
        let o = outlines(w);
        r.ok(
            o.len() == 1 && (o[0][0].x - (-40.0)).abs() < 1.0,
            format!("the outline follows the dragged sprite ({o:?})"),
        );
    });
    p.act(1, "edit2d: release", |w, _| {
        let pos = rt(w).mouse.unwrap_or_default();
        w.write_message(ViewportInput::Release { pos });
    });
    p.until("edit2d: one commit", 20, |w| {
        text(w) != w.resource::<Before>().0
    });
    p.act(6, "edit2d: after the release", |w, r| {
        let t = text(w);
        let line = t.lines().find(|l| l.contains("\"hero\"")).unwrap_or("");
        r.ok(
            line.contains("translation: (-20.0, 10.0, 1.0)") || line.contains("translation: (-20"),
            format!("the release wrote the move in XY: {line}"),
        );
        let label = session(w)
            .docs()
            .get(FLAT)
            .and_then(|d| d.undo_label().map(str::to_string));
        r.ok(
            label.as_deref() == Some("Move Hero"),
            format!("as one undo step named {label:?}"),
        );
        r.ok(
            (local_x(w, "hero") + 20.0).abs() < 0.5,
            "and the world is spawned again from it",
        );
        w.write_message(StudioCommand::Save);
    });
    view_shot(p, shots, "edit2d_moved");
    {
        let disk = disk.clone();
        p.until("edit2d: saved", 20, move |w| {
            fs::read_to_string(&disk).is_ok_and(|d| d == text(w))
        });
    }
    {
        let disk = disk.clone();
        p.act(4, "edit2d: the saved file", move |w, r| {
            let d = fs::read_to_string(&disk).unwrap_or_default();
            r.ok(
                d != SCENE && d == text(w),
                "Save wrote the moved scene to disk",
            );
            r.ok(
                session(w).docs().get(FLAT).is_some_and(|d| !d.is_dirty()),
                "and the document is clean",
            );
            r.ok(
                d.contains("// The 2D edit mode check"),
                "the comment survives",
            );
            w.write_message(StudioCommand::Undo);
        });
    }
    p.act(6, "edit2d: one undo", |w, r| {
        r.ok(
            text(w) == w.resource::<Before>().0,
            "one Undo takes the drag back, byte for byte",
        );
        r.ok(
            (local_x(w, "hero") + 60.0).abs() < 1e-3,
            "and the world follows it",
        );
        r.ok(
            rt(w).mode == EditMode::TwoD,
            "the viewport stays in 2D",
        );
    });
}
