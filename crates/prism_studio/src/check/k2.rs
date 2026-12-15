//! The scripted check of **K2, editor extensions**: a package of kind `editor-tool` is installed
//! from the registry, runs in a VM of its own and extends the Studio: a command (palette, menu),
//! a panel built with `ui`, a viewport tool with gizmos, a generator with a form, an asset kind
//! with an inspector, a hook. One undo step per command, a permission that was not approved fails
//! with a clear error, a runaway loop is stopped by the budget, the files of a linked package are
//! hot-reloaded, and the Marketplace turns an extension on and off and approves its permissions.
//!
//! The extensions that ship with the registry (`prism.array-tool`, `prism.dungeon-gen`) are proved
//! against the reference array maths and the dungeon's rules in `prism_studio_core/tests/extensions.rs`,
//! and used from the Marketplace in `check/k5.rs`.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use bevy_prism::inspector_core::ErrorLog;
use gobo_host::Value;
use prism_studio_core::ext::{Settings, Status, settings};
use prism_studio_core::pkg::Permission;
use prism_studio_core::pkg::install::Op;

use super::k1::{idle, installed, m, make, publish};
use super::*;
use crate::dock::DockCmd;
use crate::ext_ui::{Arg, ExtCmd, ExtState, GenEvent};
use crate::market_ui::{MarketCmd, Tab};

const EXT: &str = "t.ext";
const SCENE: &str = "assets/k2.scene.ron";
const SCENE_TEXT: &str = "(\n    version: 1,\n    role: Level,\n    name: \"K2\",\n    entities: [\n        ( id: \"hero\", name: \"Hero\" ),\n    ],\n)\n";

const MAIN: &str = r#"
use editor
use ui
use ui::Widget
use math
use math::Vec3

fn activate() {
    editor::command("pair", "K2 pair", "pair")
    editor::command_menu("pair", "Tools/K2 pair")
    editor::command("peek", "K2 peek", "peek")
    editor::command("spin", "K2 spin", "spin")
    editor::panel("pan", "K2 panel", "panel")
    editor::tool("pen", "K2 pen", "pointer", "draw")
    editor::generator("row", "K2 row", "make")
    editor::generator_int("row", "n", "Tiles", 3, 1, 20)
    editor::asset_kind("thing", ".k2thing.ron", "K2 thing")
    editor::kind_inspector("thing", "inspect")
    editor::on_save("saved")
}

fn pair() {
    let doc = editor::active_document()
    let a = editor::spawn(doc, "K2 A", "")
    let _b = editor::spawn(doc, "K2 B", a)
}

fn peek() -> string {
    editor::read_file("/etc/hosts")
}

fn spin() {
    var n = 0
    while true { n += 1 }
}

fn bump() {
    editor::set_state_int("clicks", editor::state_int("clicks", 0) + 1)
}

fn panel() -> Widget {
    let n = editor::state_int("clicks", 0)
    ui::column("gap: 4", [ui::text("K2 hello {n}", ""), ui::button("K2 go", "id: go; on_click: bump")])
}

fn pointer(e: Pointer) {
    if e.kind == "press" and e.hit {
        editor::set_state_float("x", e.at.x)
    }
}

fn draw() {
    editor::gizmo_box(Vec3::new(editor::state_float("x", 0.0), 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0), "orange")
}

fn make() {
    let n = editor::param_int("n")
    let h = editor::new_scene("K2 row")
    for i in math::range(n) {
        let _id = editor::scene_entity(h, "Tile", "", Vec3::new(i as float * 2.0, 0.0, 0.0))
    }
    editor::scene_write(h, "k2_row.scene.ron", false)
}

fn inspect(path: string) -> Widget {
    ui::text("K2 inspector of {path}", "")
}

fn saved(path: string) {
    editor::set_state_text("saved", path)
}
"#;

fn st(w: &World) -> &ExtState {
    w.non_send::<ExtState>()
}

fn is(w: &World, want: Status) -> bool {
    st(w)
        .host
        .get(EXT)
        .is_some_and(|e| std::mem::discriminant(&e.status) == std::mem::discriminant(&want))
}

fn run_cmd(w: &mut World, func: &str, title: &str) {
    w.write_message(StudioCommand::Ext(ExtCmd::Run {
        ext: EXT.into(),
        func: func.into(),
        title: title.into(),
    }));
}

fn names(w: &World) -> Vec<String> {
    studio(w)
        .scene
        .source
        .as_ref()
        .map(|s| s.entities.iter().map(|e| e.name.clone()).collect())
        .unwrap_or_default()
}

fn count_text(w: &mut World, needle: &str) -> usize {
    let mut q = w.query::<&Text>();
    q.iter(w).filter(|t| t.0.contains(needle)).count()
}

fn sends(w: &mut World, f: impl Fn(&ExtCmd) -> bool) -> usize {
    let pick = |c: &StudioCommand| matches!(c, StudioCommand::Ext(e) if f(e));
    let a = w
        .query::<&crate::ui::StudioButton>()
        .iter(w)
        .filter(|b| pick(&b.0))
        .count();
    let b = w
        .query::<&Clickable>()
        .iter(w)
        .filter(|c| pick(&c.command))
        .count();
    a + b
}

fn problems(w: &World) -> Vec<String> {
    w.resource::<ErrorLog>()
        .entries()
        .iter()
        .filter(|e| e.owner.starts_with("ext:"))
        .map(|e| format!("{}: {}", e.owner, e.message))
        .collect()
}

#[derive(Resource)]
struct Mark(usize);

#[derive(Resource)]
struct Clock(Instant);

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());

    // ---- publish and install ------------------------------------------------------------------
    {
        let tmp = tmp.clone();
        p.act(2, "K2: publish an editor-tool package", move |_, r| {
            let toml = "[package]\nid = \"t.ext\"\nversion = \"1.0.0\"\nname = \"Check extension\"\ndescription = \"An extension of the check.\"\nkinds = [\"editor-tool\"]\ntags = [\"check\"]\npermissions = [\"fs:outside-project\"]\n[contents]\neditor = \"editor/\"\n";
            let dir = make(&tmp.join("src-ext"), toml, &[("editor/main.gobo", MAIN)]);
            let done = publish(&dir);
            r.ok(done.is_ok(), format!("t.ext is published ({done:?})"));
        });
    }
    p.act(2, "K2: write the scene and open it", {
        let root = root.clone();
        move |w, _| {
            let _ = fs::write(root.join(SCENE), SCENE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: SCENE.into(),
                line: None,
            });
        }
    });
    p.until("K2: the scene is open", 40, |w| {
        studio(w).scene.current.as_deref() == Some(SCENE) && studio(w).scene.scene.is_some()
    });
    p.act(2, "K2: install the package from the Marketplace", |w, _| {
        m(
            w,
            MarketCmd::Install {
                id: EXT.into(),
                version: None,
            },
        );
    });
    idle(p, "K2: the install finished");
    p.until("K2: the extension is active", 20, |w| is(w, Status::Active));

    // ---- what it registered ---------------------------------------------------------------------
    p.act(4, "K2: a VM, its registrations, the menu", |w, r| {
        let e = st(w).host.get(EXT).expect("the extension");
        let regs = e.regs().expect("registrations");
        r.ok(
            regs.commands.len() == 3
                && regs.panels.len() == 1
                && regs.tools.len() == 1
                && regs.generators.len() == 1
                && regs.kinds.len() == 1,
            format!(
                "3 commands, a panel, a tool, a generator and a kind ({} {} {} {} {})",
                regs.commands.len(),
                regs.panels.len(),
                regs.tools.len(),
                regs.generators.len(),
                regs.kinds.len()
            ),
        );
        r.ok(
            studio(w)
                .ext_menu
                .iter()
                .any(|i| i.title == "K2 pair" && i.ext == EXT),
            format!("Tools has the entry ({:?})", studio(w).ext_menu),
        );
        let cmds: Vec<String> = crate::ext_ui::commands_of(w)
            .into_iter()
            .map(|c| c.title)
            .collect();
        for t in [
            "K2 pair",
            "K2 peek",
            "Generate: K2 row",
            "Open panel: K2 panel",
            "Tool: K2 pen",
        ] {
            r.ok(
                cmds.iter().any(|c| c == t),
                format!("the palette lists `{t}`"),
            );
        }
        r.ok(
            problems(w).is_empty(),
            format!("no problems ({:?})", problems(w)),
        );
    });

    // ---- a command: one undo step -----------------------------------------------------------------
    p.act(2, "K2: run the command", |w, _| {
        w.insert_resource(Mark(session(w).timeline().len()));
        run_cmd(w, "main::pair", "K2 pair");
    });
    p.act(8, "K2: two entities, one undo step", |w, r| {
        let n = names(w);
        r.ok(
            n.contains(&"K2 A".to_string()) && n.contains(&"K2 B".to_string()),
            format!("the command added the pair ({n:?})"),
        );
        let now = session(w).timeline().len();
        r.ok(
            now == w.resource::<Mark>().0 + 1,
            format!("one undo step ({} -> {now})", w.resource::<Mark>().0),
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(
        8,
        "K2: undo takes both away, redo brings them back",
        |w, r| {
            r.ok(
                !names(w).iter().any(|n| n.starts_with("K2 ")),
                format!("undo removed both ({:?})", names(w)),
            );
            w.write_message(StudioCommand::Redo);
        },
    );
    p.act(8, "K2: redo", |w, r| {
        r.ok(
            names(w).iter().filter(|n| n.starts_with("K2 ")).count() == 2,
            format!("redo restored both ({:?})", names(w)),
        );
    });

    // ---- the on-save hook ----------------------------------------------------------------------------
    p.act(2, "K2: save", |w, _| {
        w.write_message(StudioCommand::Save);
    });
    p.until("K2: the save hook ran with the file", 10, |w| {
        matches!(
            st(w).host.get(EXT).and_then(|e| e.state("saved")),
            Some(Value::Str(s)) if s.ends_with("k2.scene.ron")
        )
    });

    // ---- the panel ------------------------------------------------------------------------------------
    p.act(2, "K2: open the panel", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Open(format!(
            "{}{EXT}.pan",
            crate::ext_ui::PANEL_PREFIX
        ))));
    });
    p.until("K2: the panel is drawn", 20, |w| {
        count_text(w, "K2 hello 0") >= 1
    });
    p.act(4, "K2: the button is wired to its handler", |w, r| {
        let n = sends(
            w,
            |c| matches!(c, ExtCmd::Event { ext, func, .. } if ext == EXT && func == "main::bump"),
        );
        r.ok(n == 1, format!("one widget calls `bump` ({n})"));
        w.write_message(StudioCommand::Ext(ExtCmd::Event {
            ext: EXT.into(),
            func: "main::bump".into(),
            arg: Arg::None,
            input: false,
        }));
    });
    p.until("K2: the panel redrew with the new state", 20, |w| {
        count_text(w, "K2 hello 1") >= 1
    });

    // ---- the viewport tool ----------------------------------------------------------------------------
    p.act(2, "K2: choose the tool and click", |w, _| {
        w.write_message(StudioCommand::Ext(ExtCmd::SetTool(Some((
            EXT.into(),
            "pen".into(),
        )))));
        w.write_message(StudioCommand::Ext(ExtCmd::Pointer {
            kind: "press".into(),
            button: 0,
            at: [3.5, 0.0, 2.0],
            hit: true,
            handle: String::new(),
            mods: [false; 3],
        }));
    });
    p.act(
        8,
        "K2: the pointer reached the script and its gizmo is drawn",
        |w, r| {
            let x = st(w).host.get(EXT).and_then(|e| e.state("x")).cloned();
            r.ok(
                matches!(x, Some(Value::Float(v)) if (v - 3.5).abs() < 1e-6),
                format!("the click's world position arrived ({x:?})"),
            );
            r.ok(
                st(w).tool == Some((EXT.into(), "pen".into())) && !st(w).gizmos.is_empty(),
                format!("the tool drew {} gizmo(s)", st(w).gizmos.len()),
            );
            w.write_message(StudioCommand::Ext(ExtCmd::SetTool(None)));
        },
    );
    p.act(4, "K2: the tool is put away", |w, r| {
        r.ok(
            st(w).tool.is_none() && st(w).gizmos.is_empty(),
            "no tool, no gizmos",
        );
    });

    // ---- a generator ----------------------------------------------------------------------------------
    p.act(2, "K2: open the generator's form", |w, _| {
        w.write_message(StudioCommand::Ext(ExtCmd::Generate {
            ext: EXT.into(),
            id: "row".into(),
        }));
    });
    p.act(6, "K2: set a parameter and generate", |w, r| {
        r.ok(
            st(w)
                .form
                .as_ref()
                .is_some_and(|f| f.generator.params.len() == 1),
            "the form has the one parameter",
        );
        w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Set(
            "n".into(),
            Arg::Num(5.0),
        ))));
        w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Run)));
    });
    {
        let root = root.clone();
        p.until("K2: the scene file exists", 20, move |_| {
            root.join("assets/k2_row.scene.ron").exists()
        });
    }
    {
        let root = root.clone();
        p.act(6, "K2: five tiles, one project step", move |w, r| {
            let text = fs::read_to_string(root.join("assets/k2_row.scene.ron")).unwrap_or_default();
            r.ok(
                text.matches("name: \"Tile\"").count() == 5,
                format!("five tiles in the generated scene ({} bytes)", text.len()),
            );
            r.ok(st(w).form.is_none(), "the form closed");
            r.ok(
                session(w).project_undo().undo_label() == Some("K2 row"),
                format!(
                    "one project step ({:?})",
                    session(w).project_undo().undo_label()
                ),
            );
        });
    }

    // ---- an asset kind ----------------------------------------------------------------------------------
    {
        let root = root.clone();
        p.act(2, "K2: a file of the kind", move |_, _| {
            let _ = fs::write(root.join("assets/box.k2thing.ron"), "()\n");
        });
    }
    p.act(8, "K2: the registry knows the kind", |w, r| {
        let k = session(w).registry().kind_of("box.k2thing.ron");
        r.ok(
            k.as_ref().is_some_and(|k| k.as_str() == "thing"),
            format!("`.k2thing.ron` is the kind `thing` ({k:?})"),
        );
        w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::Click {
            path: "box.k2thing.ron".into(),
            extend: false,
            range: false,
        }));
    });
    p.until("K2: Properties shows the extension's inspector", 30, |w| {
        count_text(w, "K2 inspector of box.k2thing.ron") >= 1
    });

    // ---- a permission that was not approved, and a runaway loop -------------------------------------------
    p.act(
        2,
        "K2: read outside the project without approval",
        |w, _| {
            run_cmd(w, "main::peek", "K2 peek");
        },
    );
    p.act(6, "K2: it fails with a clear error", |w, r| {
        let e = st(w).last_error.clone().unwrap_or_default();
        r.ok(
            e.contains("fs:outside-project") && e.contains("approve"),
            format!("the error names the permission and what to do ({e})"),
        );
        w.insert_resource(Clock(Instant::now()));
        run_cmd(w, "main::spin", "K2 spin");
    });
    p.act(6, "K2: a runaway loop was stopped", |w, r| {
        let e = st(w).last_error.clone().unwrap_or_default();
        let took = w.resource::<Clock>().0.elapsed();
        r.ok(
            e.contains("budget") && took.as_secs() < 5,
            format!("stopped by the budget in {took:?} ({e})"),
        );
        r.ok(
            is(w, Status::Active),
            "the extension still runs after the failure",
        );
        r.ok(
            problems(w).iter().any(|p| p.contains("budget")),
            format!("the failure is in Problems ({:?})", problems(w)),
        );
    });

    // ---- the Installed tab: permissions and on / off ----------------------------------------------------
    p.act(2, "K2: the Installed tab", |w, _| {
        m(w, MarketCmd::Tab(Tab::Installed));
        w.write_message(StudioCommand::Dock(DockCmd::Open(
            "studio.marketplace".into(),
        )));
    });
    p.until("K2: the row has its controls", 20, |w| {
        sends(
            w,
            |c| matches!(c, ExtCmd::Approve { ext, on: true } if ext == EXT),
        ) >= 1
    });
    p.act(4, "K2: an Allow and a Turn off button", |w, r| {
        r.ok(
            sends(
                w,
                |c| matches!(c, ExtCmd::Enable { ext, on: false } if ext == EXT),
            ) >= 1,
            "the row can turn the extension off",
        );
        w.write_message(StudioCommand::Ext(ExtCmd::Approve {
            ext: EXT.into(),
            on: true,
        }));
    });
    {
        let root = root.clone();
        p.act(
            8,
            "K2: approved: saved in the project's settings",
            move |w, r| {
                let s: Settings = settings::load(&root);
                r.ok(
                    s.approved
                        .get(EXT)
                        .is_some_and(|p| p.contains(&Permission::FsOutsideProject)),
                    format!(
                        "`.prism/extensions.toml` has the approval ({:?})",
                        s.approved
                    ),
                );
                w.non_send_mut::<ExtState>().last_error = None;
                run_cmd(w, "main::peek", "K2 peek");
            },
        );
    }
    p.act(6, "K2: the same call is no longer refused", |w, r| {
        let e = st(w).last_error.clone().unwrap_or_default();
        r.ok(
            !e.contains("approve"),
            format!("after approval the call is not a permission error ({e:?})"),
        );
        w.write_message(StudioCommand::Ext(ExtCmd::Enable {
            ext: EXT.into(),
            on: false,
        }));
    });
    p.until("K2: turned off", 10, |w| is(w, Status::Disabled));
    p.act(6, "K2: off: no menu entry", |w, r| {
        r.ok(
            !studio(w).ext_menu.iter().any(|i| i.ext == EXT),
            "the Tools entry is gone",
        );
        w.write_message(StudioCommand::Ext(ExtCmd::Enable {
            ext: EXT.into(),
            on: true,
        }));
    });
    p.until("K2: turned on again", 10, |w| is(w, Status::Active));
    p.act(4, "K2: on: back", |w, r| {
        r.ok(
            studio(w).ext_menu.iter().any(|i| i.ext == EXT),
            "the Tools entry is back",
        );
        m(w, MarketCmd::Tab(Tab::Browse));
    });

    // ---- hot reload of a linked package --------------------------------------------------------------------
    p.act(2, "K2: remove the installed copy", |w, _| {
        m(w, MarketCmd::Remove(EXT.into()));
    });
    idle(p, "K2: removed");
    {
        let tmp = tmp.clone();
        p.act(4, "K2: link a dev package", move |w, r| {
            r.ok(
                installed(w).is_empty(),
                format!("clean ({:?})", installed(w)),
            );
            let toml = "[package]\nid = \"t.ext\"\nversion = \"1.0.0\"\nname = \"Dev\"\nkinds = [\"editor-tool\"]\n[contents]\neditor = \"editor/\"\n";
            let dir: PathBuf = make(
                &tmp.join("dev-ext"),
                toml,
                &[(
                    "editor/main.gobo",
                    "use editor\nfn activate() {\n    editor::command(\"one\", \"K2 one\", \"one\")\n}\nfn one() {\n    editor::toast(\"one\")\n}\n",
                )],
            );
            let mut studio = w.resource_mut::<Studio>();
            let s = studio.session.as_mut().expect("a session");
            match s.pkg_plan(&Op::Link { dir }) {
                Ok(plan) => r.ok(s.pkg_apply(&plan).is_ok(), "linked"),
                Err(e) => r.ok(false, format!("link plan: {e}")),
            }
        });
    }
    p.until("K2: the linked extension is active", 20, |w| {
        st(w)
            .host
            .get(EXT)
            .and_then(|e| e.regs())
            .is_some_and(|r| r.commands.iter().any(|c| c.id == "one"))
    });
    {
        let tmp = tmp.clone();
        p.act(2, "K2: edit its script", move |_, _| {
            let _ = fs::write(
                tmp.join("dev-ext/editor/main.gobo"),
                "use editor\nfn activate() {\n    editor::command(\"two\", \"K2 two\", \"two\")\n}\nfn two() {\n    editor::toast(\"two\")\n}\n",
            );
        });
    }
    p.until("K2: the edit was loaded without restarting", 20, |w| {
        st(w)
            .host
            .get(EXT)
            .and_then(|e| e.regs())
            .is_some_and(|r| r.commands.len() == 1 && r.commands[0].id == "two")
    });
    {
        let tmp = tmp.clone();
        p.act(2, "K2: break its script", move |_, _| {
            let _ = fs::write(
                tmp.join("dev-ext/editor/main.gobo"),
                "use editor\nfn activate() {\n    this is not gobo\n}\n",
            );
        });
    }
    p.until("K2: the error is in Problems", 20, |w| {
        !problems(w).is_empty()
    });
    p.act(4, "K2: the last good version keeps running", |w, r| {
        r.ok(
            st(w)
                .host
                .get(EXT)
                .and_then(|e| e.regs())
                .is_some_and(|r| r.commands.iter().any(|c| c.id == "two")),
            "the commands of the last version that compiled are still there",
        );
        r.ok(
            problems(w).iter().any(|p| p.starts_with("ext:t.ext")),
            format!("Problems names the extension ({:?})", problems(w)),
        );
    });

    // ---- leave the fixture as it was found --------------------------------------------------------------------
    p.act(2, "K2: unlink", |w, _| {
        m(w, MarketCmd::Remove(EXT.into()));
    });
    idle(p, "K2: unlinked");
    {
        let root = root.clone();
        p.act(8, "K2: clean up", move |w, r| {
            r.ok(installed(w).is_empty(), "no package is left");
            r.ok(
                st(w).host.get(EXT).is_none() && problems(w).is_empty(),
                format!(
                    "the extension and its problems are gone ({:?})",
                    problems(w)
                ),
            );
            for f in [
                SCENE,
                "assets/k2_row.scene.ron",
                "assets/box.k2thing.ron",
                ".prism/extensions.toml",
            ] {
                let _ = fs::remove_file(root.join(f));
            }
        });
    }
}
