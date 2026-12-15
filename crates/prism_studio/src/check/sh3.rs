//! SH3 in the scripted check: the viewport toolbar's menus, the view settings reaching the camera,
//! new entities at the camera focus, the pinned Game tab with its card and the input capture.

use super::viewport::{STAGE, rt};
use super::*;
use crate::scene_model::{Preset, SceneCmd};
use crate::viewport::Rt;
use crate::viewport::camera::EditorCamera;
use crate::viewport::model::{Shading, ShowItem, ViewportCmd};
use crate::viewport::ui::{VpMenu, menu_command, menu_items};

fn any_text(w: &mut World, needle: &str) -> bool {
    let mut q = w.query::<&Text>();
    q.iter(w).any(|t| t.0.contains(needle))
}

fn name_exists(w: &mut World, id: &str) -> bool {
    let mut q = w.query::<&Name>();
    q.iter(w).any(|n| n.as_str() == id)
}

pub fn run(p: &mut Prog) {
    p.act(3, "SH3: open the stage in its viewport", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: STAGE.into(),
            line: None,
        });
    });
    p.until("the viewport is on screen", 240, |w| {
        let r = rt(w);
        r.surface && r.built_for.as_ref().is_some_and(|b| b.0 == STAGE) && !r.by_id.is_empty()
    });
    p.act(
        4,
        "the toolbar floats over the stage with its menus",
        |w, r| {
            // shading, Show, the narrow bar's one menu, and the camera menu of the axis gizmo
            let menus = w.query::<&VpMenu>().iter(w).count();
            r.ok(
                menus == 4,
                format!("Shading, Show, View and Camera are menu buttons ({menus})"),
            );
            let bar = name_exists(w, "studio.viewport.toolbar");
            r.ok(bar, "the toolbar overlay exists");
            let s = &studio(w).viewport;
            let n = menu_items(VpMenu::Shading, s).len();
            r.ok(
                n == 3,
                format!("the Lit menu lists Lit, Unlit and Wire ({n})"),
            );
            r.ok(
                menu_command(VpMenu::Shading, "shading:Unlit")
                    == Some(StudioCommand::Viewport(ViewportCmd::SetShading(
                        Shading::Unlit,
                    )))
                    && menu_command(VpMenu::Camera, "fov:90")
                        == Some(StudioCommand::Viewport(ViewportCmd::SetFov(90.0)))
                    && menu_command(VpMenu::Show, "show:stats")
                        == Some(StudioCommand::Viewport(ViewportCmd::ToggleShow(
                            ShowItem::Stats,
                        )))
                    && menu_command(VpMenu::Show, "nope").is_none(),
                "a menu choice is a viewport command",
            );
        },
    );
    p.act(4, "the Camera and Lit choices reach the view", |w, _| {
        for c in [
            ViewportCmd::SetFov(90.0),
            ViewportCmd::SetFlySpeed(12.0),
            ViewportCmd::SetShading(Shading::Unlit),
            ViewportCmd::ToggleShow(ShowItem::Stats),
        ] {
            w.write_message(StudioCommand::Viewport(c));
        }
    });
    p.act(
        6,
        "the camera follows, the chip counts the entities",
        |w, r| {
            let cam = rt(w).cam;
            r.ok(
                (cam.fov_y.to_degrees() - 90.0).abs() < 0.1 && (cam.fly_speed - 12.0).abs() < 0.01,
                format!(
                    "the edit camera has the chosen field of view and speed ({:.0}°, {})",
                    cam.fov_y.to_degrees(),
                    cam.fly_speed
                ),
            );
            r.ok(
                !any_text(w, "Edit World"),
                "the \"Edit World · Lit\" label is gone: the shading menu says the mode",
            );
            r.ok(any_text(w, " entities"), "Stats shows the entity count");
            for c in [
                ViewportCmd::SetFov(50.0),
                ViewportCmd::SetFlySpeed(6.0),
                ViewportCmd::SetShading(Shading::Lit),
                ViewportCmd::ToggleShow(ShowItem::Stats),
            ] {
                w.write_message(StudioCommand::Viewport(c));
            }
        },
    );
    // New entities spawn where the camera looks.
    p.act(
        4,
        "the camera looks at a point and a cube is created",
        |w, _| {
            w.resource_mut::<Rt>().cam = EditorCamera {
                focus: Vec3::new(3.0, 0.0, 4.0),
                ..EditorCamera::default()
            };
        },
    );
    p.act(4, "Create a cube", |w, r| {
        let f = studio(w).viewport.focus;
        r.ok(
            f.distance(Vec3::new(3.0, 0.0, 4.0)) < 0.01,
            format!("the Studio knows the focus ({f})"),
        );
        w.write_message(StudioCommand::Scene(SceneCmd::Create {
            preset: Preset::Cube,
            parent: None,
        }));
    });
    p.act(4, "the cube is at the focus", |w, r| {
        let text = doc_text(w, STAGE);
        r.ok(
            text.contains("3.0, 0.0, 4.0"),
            "the new entity has a Transform at the camera focus",
        );
        w.write_message(StudioCommand::Undo);
    });
    // The Game tab.
    p.act(4, "SH3: the Game tab", |w, _| {
        w.write_message(StudioCommand::ShowGame);
    });
    p.act(6, "the card shows and the viewport sleeps", |w, r| {
        r.ok(studio(w).view.game, "the Game tab is the active tab");
        r.ok(
            name_exists(w, "studio.tab.game") || any_text(w, "Game"),
            "the pinned Game tab is in the strip",
        );
        // (UX1c: a stopped game shows the open scene through its camera, labelled Preview)
        r.ok(
            any_text(w, "Preview") || any_text(w, "This scene has no camera"),
            "the tab shows the scene's preview, not a running game",
        );
        r.ok(
            !any_text(w, "Game is not running"),
            "the old 'not running' card is gone",
        );
        r.ok(
            !rt(w).surface,
            "no viewport surface is on screen (the loop sleeps)",
        );
        w.write_message(StudioCommand::GameCapture(true));
    });
    p.act(3, "no capture without a game", |w, r| {
        r.ok(
            !studio(w).view.game_capture,
            "a click cannot capture input when no game runs",
        );
        w.resource_mut::<Studio>().view.game_capture = true;
        key_event(w, KeyCode::Escape, ButtonState::Pressed);
    });
    p.act(3, "Esc releases", |w, r| {
        key_event(w, KeyCode::Escape, ButtonState::Released);
        r.ok(
            !studio(w).view.game_capture,
            "Esc releases the captured input",
        );
    });
    p.act(3, "a scene tab brings the stage back", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: STAGE.into(),
            line: None,
        });
    });
    p.until("the surface is back", 120, |w| {
        rt(w).surface && !studio(w).view.game
    });
}
