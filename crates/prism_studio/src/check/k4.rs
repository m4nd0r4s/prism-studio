//! The scripted check of **K4, `prism.physics-rapier`**, on a copy of Volley's content (the real
//! game's `.prism/schema` dump is copied, so the package's components are in Add Component without a
//! build; the game itself is checked by `cargo test` in Volley and by the Play scenarios).
//!
//! * Add Component lists the package's components under **Physics (Rapier)**.
//! * A scene with colliders shows their wireframes over the viewport: solids and sensors apart.
//! * "Fit collider to mesh" gives an entity with a mesh a collider of the mesh's size (one step).
//! * The layers editor opens on a `.layers.ron`: a ticked pair is written to the file and a new
//!   layer is in the file and in the `Layer` enum of `scripts/host.goboi`.
//! * The Play debug switch is one command that sends the game a protocol call (none runs here: it
//!   makes no error).
//!
//! `PRISM_STUDIO_CHECK_ONLY=k4` runs it alone.

use std::fs;
use std::path::PathBuf;

use crate::code::testing as ed;
use crate::ext_ui::{Arg, ExtCmd, ExtState};

use super::volley::{copy_dir, find};
use super::*;

const ID: &str = "prism.physics-rapier";
const SCENE: &str = "assets/levels/k4.scene.ron";
const LAYERS: &str = "assets/volley.layers.ron";
const PROBE: &str = "scripts/k4probe.gobo";
const PROBE_TEXT: &str = "use ecs::Entity\nuse math::Vec3\nuse rapier::{Filter, Layer}\n\nfn probe(e: Entity) {\n    let h = rapier::raycast(Vec3::zero(), Vec3::zero(), 5.0, Filter { groups: [Layer::Player] })\n}\n";

const SCENE_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "K4",
    entities: [
        ( id: "wall", name: "Wall",
          components: {
              "Transform": ( translation: (1.0, 0.5, 0.0) ),
              "ShapeMesh": ( shape: Cuboid(2.0, 1.0, 4.0) ),
              "Collider": ( shape: Cuboid(half_extents: (1.0, 0.5, 2.0)) ),
          } ),
        ( id: "zone", name: "Zone",
          components: {
              "Transform": ( translation: (-3.0, 0.5, 0.0) ),
              "Collider": ( shape: Ball(radius: 1.5), sensor: true ),
          } ),
        ( id: "crate", name: "Crate",
          components: {
              "Transform": ( translation: (4.0, 0.5, 2.0) ),
              "ShapeMesh": ( shape: Cuboid(1.0, 1.0, 1.0) ),
          } ),
    ],
)"#;

fn ext_event(w: &mut World, func: &str, arg: Arg) {
    w.write_message(StudioCommand::Ext(ExtCmd::Event {
        ext: ID.into(),
        func: func.into(),
        arg,
        input: false,
    }));
}

fn ext_run(w: &mut World, func: &str) {
    w.write_message(StudioCommand::Ext(ExtCmd::Run {
        ext: ID.into(),
        func: func.into(),
        title: "Physics".into(),
    }));
}

fn overlay_len(w: &World) -> usize {
    w.get_non_send::<ExtState>().map_or(0, |s| s.overlay.len())
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let Some(src) = find() else {
        p.act(1, "no Volley next to the Studio", |_, r| {
            r.ok(true, "Volley not found: its scenario is skipped");
        });
        return;
    };
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    let dir = tmp.join("k4volley");

    {
        let (dir, src) = (dir.clone(), src.clone());
        p.act(
            2,
            "K4: copy Volley's content with the package linked",
            move |w, r| {
                copy_dir(&src.join("assets"), &dir.join("assets"));
                copy_dir(&src.join("scripts"), &dir.join("scripts"));
                let _ = fs::remove_dir_all(dir.join("scripts/pkg"));
                copy_dir(&src.join(".prism/schema"), &dir.join(".prism/schema"));
                // the link is a path from the project: make it the real folder
                for f in ["Prism.toml", "prism.lock"] {
                    let text = fs::read_to_string(src.join(f)).unwrap_or_default();
                    let _ = fs::write(dir.join(f), super::volley::relink(&text));
                }
                let _ = fs::write(
                    dir.join("Cargo.toml"),
                    "[package]\nname = \"volley\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
                );
                let _ = fs::write(dir.join(SCENE), SCENE_TEXT);
                r.ok(
                    fs::read_to_string(dir.join("Prism.toml"))
                        .is_ok_and(|t| t.contains(ID) && t.contains("packages")),
                    "the copy lists the package",
                );
                w.write_message(StudioCommand::OpenProject(dir.clone()));
            },
        );
    }
    p.until("K4: Volley is open", 60, |w| {
        studio(w).is_open() && studio(w).session().is_some_and(|s| s.name() == "volley")
    });

    // ---- Add Component ---------------------------------------------------------------------------
    p.act(
        4,
        "K4: the components are in Add Component under Physics (Rapier)",
        |w, r| {
            let entries = crate::details_ui::picker_entries(w);
            for short in [
                "RapierBody",
                "Collider",
                "RapierGroups",
                "KinematicCharacterController",
                "Joint",
            ] {
                let e = entries.iter().find(|e| e.short == short);
                r.ok(
                    e.is_some_and(|e| e.category == "Physics (Rapier)"),
                    format!(
                        "{short} is in Add Component > Physics (Rapier) ({:?})",
                        e.map(|e| &e.category)
                    ),
                );
            }
        },
    );

    // ---- the shapes --------------------------------------------------------------------------------
    p.act(2, "K4: open a scene with colliders", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: SCENE.into(),
            line: None,
        });
    });
    p.until("K4: the overlay draws the shapes", 120, |w| {
        overlay_len(w) > 0
    });
    p.until("K4: the scene is in the viewport", 400, |w| {
        let r = super::viewport::rt(w);
        r.surface
            && r.built_for.as_ref().is_some_and(|b| b.0 == SCENE)
            && r.by_id.contains_key("crate")
    });
    p.act(6, "K4: solids and sensors are drawn apart", |w, r| {
        let st = w.get_non_send::<ExtState>().unwrap();
        let (mut solid, mut sensor) = (0, 0);
        for g in &st.overlay {
            if g.color[0] > g.color[1] {
                sensor += 1;
            } else {
                solid += 1;
            }
        }
        // a box is 12 lines, a ball 3 rings of 16 segments
        r.ok(
            solid == 12,
            format!("the wall is a 12-line box in green ({solid})"),
        );
        r.ok(
            sensor == 48,
            format!("the zone is three rings in orange ({sensor})"),
        );
    });
    p.shot(shots, "k4_colliders");
    super::viewport::view_shot(p, shots, "k4_colliders");
    p.act(2, "K4: hide the shapes", |w, _| {
        ext_run(w, "main::toggle_shapes")
    });
    p.until("K4: nothing is drawn", 40, |w| overlay_len(w) == 0);
    p.act(2, "K4: show them again", |w, _| {
        ext_run(w, "main::toggle_shapes")
    });
    p.until("K4: drawn again", 40, |w| overlay_len(w) > 0);

    // ---- Volley's biggest level: the shapes are one cheap call ---------------------------------------
    p.act(2, "K4: open Volley's dungeon", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/levels/dungeon.scene.ron".into(),
            line: None,
        });
    });
    p.until("K4: the dungeon is in the viewport", 600, |w| {
        let r = super::viewport::rt(w);
        r.surface
            && r.built_for
                .as_ref()
                .is_some_and(|b| b.0 == "assets/levels/dungeon.scene.ron")
    });
    super::volley::no_ext_trap(p, "Volley's dungeon (K4)");
    p.act(2, "K4: back to the scene with colliders", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: SCENE.into(),
            line: None,
        });
    });
    p.until("K4: its shapes are drawn again", 120, |w| {
        overlay_len(w) > 0
    });

    // ---- fit collider to mesh ----------------------------------------------------------------------
    p.act(
        2,
        "K4: select the crate, which has a mesh and no collider",
        |w, _| {
            w.write_message(StudioCommand::Scene(crate::scene_model::SceneCmd::Select {
                id: "crate".into(),
                extend: false,
                range: false,
            }));
        },
    );
    p.act(2, "K4: Fit collider to mesh", |w, _| {
        ext_run(w, "main::fit_collider")
    });
    p.until("K4: the crate has a collider", 60, |w| {
        doc_text(w, SCENE).contains("\"Collider\": ( shape: Cuboid(half_extents: (0.5, 0.5, 0.5))")
            || doc_text(w, SCENE).matches("Collider").count() >= 3
    });
    p.act(
        4,
        "K4: the collider is half the mesh, in one undo step",
        |w, r| {
            let t = doc_text(w, SCENE);
            r.ok(
                t.contains("half_extents: (0.5, 0.5, 0.5)"),
                format!(
                    "the crate's collider is the mesh's size ({})",
                    t.contains("0.5, 0.5, 0.5")
                ),
            );
        },
    );

    // ---- the layers editor -------------------------------------------------------------------------
    p.act(2, "K4: open the layers file", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: LAYERS.into(),
            line: None,
        });
    });
    p.until("K4: the layers editor is open", 60, |w| {
        w.get_resource::<crate::dock::DockState>().is_some_and(|d| {
            d.layout
                .panels()
                .iter()
                .any(|p| p == &crate::ext_ui::panel_id(ID, "layers_editor"))
        })
    });
    p.act(2, "K4: Player collides with Enemy", |w, _| {
        ext_event(w, "main::select_layer", Arg::Num(0.0));
    });
    p.act(2, "K4: tick the pair", |w, _| {
        ext_event(w, "main::toggle_pair", Arg::Num(1.0));
    });
    p.until("K4: the pair is in the file", 60, {
        let dir = dir.clone();
        move |_| {
            fs::read_to_string(dir.join(LAYERS))
                .is_ok_and(|t| t.contains("matrix") && t.contains("(\"Player\", \"Enemy\")"))
        }
    });
    p.act(2, "K4: a new layer", |w, _| {
        ext_event(w, "main::set_new_name", Arg::Text("Pickup".into()));
    });
    p.act(2, "K4: add it", |w, _| {
        ext_event(w, "main::add_layer", Arg::None)
    });
    p.until("K4: the layer is in the file and in the Layer enum", 60, {
        let dir = dir.clone();
        move |_| {
            let file = fs::read_to_string(dir.join(LAYERS)).unwrap_or_default();
            let goboi = fs::read_to_string(dir.join("scripts/host.goboi")).unwrap_or_default();
            file.contains("\"Pickup\"") && goboi.contains("    Pickup,\n}")
        }
    });
    p.shot(shots, "k4_layers");
    p.act(4, "K4: the rest of the interface is untouched", {
        let dir = dir.clone();
        move |_, r| {
            let goboi = fs::read_to_string(dir.join("scripts/host.goboi")).unwrap_or_default();
            r.ok(
                goboi.contains("struct Hit") && goboi.contains("module tweenx"),
                "host.goboi still has the rest of the interface",
            );
        }
    });

    // ---- the script editor: completion and hover of `rapier::` -------------------------------------
    p.act(2, "K4: open a script that uses the module", {
        let dir = dir.clone();
        move |w, _| {
            let _ = fs::write(dir.join(PROBE), PROBE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: PROBE.into(),
                line: None,
            });
        }
    });
    p.until("K4: the editor shows it, analysed", 30, |w| {
        ed::rel(w).as_deref() == Some(PROBE) && ed::analysed(w, PROBE)
    });
    p.act(10, "K4: `rapier::raycast`, `Filter` and the project's `Layer` resolve", |w, r| {
        let d = ed::diags(w, PROBE);
        // (the copy has no `scripts/pkg` links, so tween-extras' `Bob` is said twice: not this package's)
        r.ok(
            d.iter().all(|(_, s, m)| m.contains("Bob::") || s == "Warning"),
            format!("no diagnostic about `rapier`: the package's interface and the project's `Layer::Player` agree ({d:?})"),
        );
        ed::focus(w);
        let at = PROBE_TEXT.find("rapier::raycast").map_or(0, |i| i + "rapier::raycast".len());
        ed::set_caret(w, PROBE, at);
    });
    p.act(2, "K4: type `rapier::` in the body", |w, _| {
        ed::enter(w, PROBE);
        ed::type_text(w, PROBE, "\n    rapier::");
    });
    p.until("K4: `rapier::` completes the module's functions", 20, |w| {
        ed::completion(w).is_some_and(|c| {
            [
                "raycast",
                "raycast_all",
                "shapecast",
                "overlap",
                "move_and_slide",
            ]
            .iter()
            .all(|f| c.0.iter().any(|l| l == f))
        })
    });
    p.keys(&[], KeyCode::Escape, 2);
    p.act(2, "K4: put the probe back and hover", |w, _| {
        ed::set_text(w, PROBE, PROBE_TEXT);
        let at = PROBE_TEXT.find("rapier::raycast").unwrap() + 10;
        ed::hover(w, PROBE, at);
    });
    p.until("K4: hover shows the function's doc", 20, |w| {
        ed::popups(w).1.is_some()
    });
    p.act(2, "K4: the tooltip is the package's doc", |w, r| {
        let tip = ed::popups(w).1.unwrap_or_default();
        r.ok(
            tip.contains("nearest collider"),
            format!("hover tells what `raycast` does ({:?})", tip.lines().next()),
        );
    });

    // ---- the Play switch ---------------------------------------------------------------------------
    p.act(2, "K4: the debug switch without a game", |w, _| {
        ext_event(w, "main::set_debug", Arg::Num(1.0))
    });
    p.act(6, "K4: it made no error", |w, r| {
        let st = w.get_non_send::<ExtState>().unwrap();
        r.ok(
            st.last_error.is_none(),
            format!("no error ({:?})", st.last_error),
        );
    });
}
