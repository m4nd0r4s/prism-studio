//! The K2 bug the hand test found, with **real pointer** clicks (the window's cursor and button
//! messages): an extension's viewport tool and its preview layer end with the extension's panel
//! (its × is clicked), with Esc, and when a Studio tool is chosen (a click on the toolbar). After
//! that nothing is drawn for the next selection. The built-in Array tool is checked for the same.
//! The Volley half of the fixes (pkg roots, the dungeon's materials) is in `check/k2fixvolley.rs`.

use std::fs;
use std::path::PathBuf;

use prism_studio_core::ext::Status;

use super::k1::{idle, m, make, publish};
use super::*;
use crate::dock::DockCmd;
use crate::ext_ui::{ExtCmd, ExtState};
use crate::market_ui::MarketCmd;
use crate::viewport::gizmo::Tool;
use crate::viewport::model::ViewportCmd;

const EXT: &str = "t.tg";
const SCENE: &str = "assets/k2fix.scene.ron";
const SCENE_TEXT: &str = "(\n    version: 1,\n    role: Level,\n    name: \"K2 fix\",\n    entities: [\n        ( id: \"hero\", name: \"Hero\" ),\n        ( id: \"other\", name: \"Other\" ),\n    ],\n)\n";

const MAIN: &str = r#"
use editor
use ui
use ui::Widget
use math
use math::Vec3

fn activate() {
    editor::command("go", "TG go", "go")
    editor::panel("pan", "TG panel", "panel")
    editor::tool("pen", "TG pen", "pointer", "draw")
}

fn go() {
    editor::open_panel("pan")
    editor::activate_tool("pen")
}

fn panel() -> Widget {
    ui::text("TG panel body", "")
}

fn pointer(kind: string, x: float, y: float, z: float) {
}

fn draw() {
    editor::gizmo_box(Vec3::new(2.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0), "orange")
}
"#;

fn st(w: &World) -> &ExtState {
    w.non_send::<ExtState>()
}

fn go(w: &mut World) {
    w.write_message(StudioCommand::Ext(ExtCmd::Run {
        ext: EXT.into(),
        func: "main::go".into(),
        title: "TG go".into(),
    }));
}

fn panel_id() -> String {
    format!("{}{EXT}.pan", crate::ext_ui::PANEL_PREFIX)
}

fn panel_open(w: &World) -> bool {
    let id = panel_id();
    w.resource::<crate::dock::DockState>()
        .layout
        .panels()
        .contains(&id)
}

pub(super) fn sending(w: &mut World, want: impl Fn(&StudioCommand) -> bool) -> Option<Entity> {
    let a = w
        .query::<(Entity, &crate::ui::StudioButton)>()
        .iter(w)
        .find(|(_, b)| want(&b.0))
        .map(|(e, _)| e);
    a.or_else(|| {
        w.query::<(Entity, &Clickable)>()
            .iter(w)
            .find(|(_, c)| want(&c.command))
            .map(|(e, _)| e)
    })
}

/// The × of the extension panel's tab.
fn panel_close(w: &mut World) -> Option<Entity> {
    let id = panel_id();
    sending(
        w,
        move |c| matches!(c, StudioCommand::Dock(DockCmd::Close(p)) if *p == id),
    )
}

/// The Rotate button of the viewport toolbar.
fn rotate_button(w: &mut World) -> Option<Entity> {
    sending(w, |c| {
        matches!(
            c,
            StudioCommand::Viewport(ViewportCmd::SetTool(Tool::Rotate))
        )
    })
}

/// The built-in Array panel's Cancel.
fn array_cancel(w: &mut World) -> Option<Entity> {
    sending(w, |c| {
        matches!(c, StudioCommand::Array(crate::array_tool::ArrayCmd::Close))
    })
}

fn live(w: &World) -> bool {
    st(w).tool.is_some()
}

fn drawn(w: &World) -> usize {
    st(w).gizmos.len()
}

fn pick(w: &mut World, id: &str) {
    scmd(
        w,
        crate::scene_model::SceneCmd::Select {
            id: id.into(),
            extend: false,
            range: false,
        },
    );
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());

    {
        let tmp = tmp.clone();
        p.act(2, "K2fix: publish an extension with a panel and a tool", move |_, r| {
            let toml = "[package]\nid = \"t.tg\"\nversion = \"1.0.0\"\nname = \"Tool guard\"\ndescription = \"A tool and its panel.\"\nkinds = [\"editor-tool\"]\ntags = [\"check\"]\n[contents]\neditor = \"editor/\"\n";
            let dir = make(&tmp.join("src-tg"), toml, &[("editor/main.gobo", MAIN)]);
            let done = publish(&dir);
            r.ok(done.is_ok(), format!("t.tg is published ({done:?})"));
        });
    }
    p.act(2, "K2fix: write the scene and open it", {
        let root = root.clone();
        move |w, _| {
            let _ = fs::write(root.join(SCENE), SCENE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: SCENE.into(),
                line: None,
            });
        }
    });
    p.until("K2fix: the scene is open", 40, |w| {
        studio(w).scene.current.as_deref() == Some(SCENE) && studio(w).scene.scene.is_some()
    });
    p.act(2, "K2fix: install the package", |w, _| {
        m(
            w,
            MarketCmd::Install {
                id: EXT.into(),
                version: None,
            },
        );
    });
    idle(p, "K2fix: the install finished");
    p.until("K2fix: the extension is active", 30, |w| {
        st(w)
            .host
            .get(EXT)
            .is_some_and(|e| matches!(e.status, Status::Active))
    });

    // 1. the panel's close button
    p.act(2, "K2fix: select Hero and run the command", |w, _| {
        pick(w, "hero");
        go(w);
    });
    p.until(
        "K2fix: the panel is open, the tool is on and previews",
        60,
        |w| panel_open(w) && live(w) && drawn(w) >= 1 && panel_close(w).is_some(),
    );
    p.shot(shots, "k2fix_tool_on");
    super::i6::real_click(p, "the panel's close button", panel_close);
    p.until(
        "K2fix: closing the panel ended the tool and cleared the preview",
        60,
        |w| !panel_open(w) && !live(w) && drawn(w) == 0,
    );
    p.act(2, "K2fix: select another entity", |w, _| pick(w, "other"));
    p.act(12, "K2fix: nothing is drawn for it", |w, r| {
        r.ok(
            !live(w) && drawn(w) == 0,
            format!(
                "no tool, no preview after the next selection ({} shapes)",
                drawn(w)
            ),
        );
    });
    p.shot(shots, "k2fix_tool_off");

    // 2. Esc
    p.act(2, "K2fix: run the command again", |w, _| {
        pick(w, "hero");
        go(w);
    });
    p.until("K2fix: the tool is on again", 60, |w| {
        live(w) && drawn(w) >= 1
    });
    p.keys(&[], KeyCode::Escape, 4);
    p.until(
        "K2fix: Esc ended the tool and cleared the preview",
        40,
        |w| !live(w) && drawn(w) == 0,
    );

    // 3. choosing a Studio tool (a real click on the toolbar)
    p.act(2, "K2fix: run the command for the third time", |w, _| go(w));
    p.until(
        "K2fix: the tool is on and the Rotate button is there",
        60,
        |w| live(w) && drawn(w) >= 1 && rotate_button(w).is_some(),
    );
    super::i6::real_click(p, "the toolbar's Rotate", rotate_button);
    p.until("K2fix: choosing Rotate ended the tool", 40, |w| {
        !live(w) && drawn(w) == 0
    });

    // 4. the built-in Array tool: close it, select another entity, nothing previews
    p.act(2, "K2fix: open the built-in Array tool on Hero", |w, _| {
        pick(w, "hero");
        w.write_message(StudioCommand::Array(crate::array_tool::ArrayCmd::Open));
    });
    p.until("K2fix: the Array panel is open", 40, |w| {
        studio(w).array.open && array_cancel(w).is_some()
    });
    super::i6::real_click(p, "the Array panel's Cancel", array_cancel);
    p.until("K2fix: the Array panel closed", 40, |w| {
        !studio(w).array.open
    });
    p.act(2, "K2fix: select another entity", |w, _| pick(w, "other"));
    p.act(
        12,
        "K2fix: the closed Array tool previews nothing",
        |w, r| {
            r.ok(
                !studio(w).array.open && studio(w).array.entity.as_deref() != Some("other"),
                "the closed Array tool does not follow the next selection",
            );
        },
    );
}
