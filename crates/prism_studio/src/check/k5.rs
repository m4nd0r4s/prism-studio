//! The scripted check of **K5, the first-party packages**, on the fixture project with a registry
//! of its own (the packages come from this repository's `packages/`, published first). For each
//! package: install from the Marketplace, use it, undo, and uninstall so that the project is left
//! as it was found.
//!
//! * **Array tool**: the built-in Array command is gone from the palette; the package brings it
//!   back. The panel shows a preview over the viewport, Cancel leaves the scene alone, Apply makes
//!   the copies as **one undo step**.
//! * **Dungeon generator**: the form generates a scene file as one project step; Undo project
//!   takes the file away. Its *Prototype grid* look names the package's own shader materials, which
//!   the install copied into `assets/packages/prism_dungeon_gen/materials/`; they are catalogued
//!   with their origin and go with the package.
//! * **Material pack**: its twelve materials land in `assets/packages/prism_material_pack/materials/`
//!   (one project step), every one has a thumbnail that is a picture, a scene can use one with no
//!   problems and `prism check` is clean; a file the person edited survives the removal, the rest
//!   goes.
//! * **Tile map** (a runtime package): the install asks before native code, then the Tile map
//!   panel and tool paint, erase, fill and add a layer, each stroke one undo step; the package goes
//!   cleanly (the game is not rebuilt here: the fixture does not wire the generated crate, which
//!   the Studio says).
//!
//! `PRISM_STUDIO_CHECK_ONLY=k5` runs it alone.

use std::fs;
use std::path::PathBuf;

use prism_studio_core::ext::Status;

use super::k1::{idle, installed, m, publish};
use super::k2fix::sending;
use super::*;
use crate::assets_ui::{Slot, ThumbCache};
use crate::ext_ui::{Arg, ExtCmd, ExtState, GenEvent};
use crate::history_ui::HistoryCmd;
use crate::market_ui::MarketCmd;

const ARRAY: &str = "prism.array-tool";
const DUNGEON: &str = "prism.dungeon-gen";
const PACK: &str = "prism.material-pack";
const TILES: &str = "prism.tilemap";
const SCENE: &str = "assets/k5.scene.ron";
const SCENE_TEXT: &str = "(\n    version: 1,\n    role: Level,\n    name: \"K5\",\n    entities: [\n        ( id: \"gem\", name: \"Gem\", components: { \"Transform\": ( translation: (0.0, 0.0, 0.0) ) } ),\n    ],\n)\n";
const MATERIALS: [&str; 12] = [
    "gold",
    "copper",
    "steel",
    "chrome",
    "plastic_red",
    "rubber",
    "ceramic",
    "neon_cyan",
    "slate",
    "sandstone",
    "concrete",
    "wood",
];

#[derive(Resource)]
struct Mark(usize);

#[derive(Resource)]
struct Blank(usize);

fn st(w: &World) -> &ExtState {
    w.non_send::<ExtState>()
}

fn active(w: &World, id: &str) -> bool {
    st(w)
        .host
        .get(id)
        .is_some_and(|e| matches!(e.status, Status::Active))
}

fn run_fn(w: &mut World, ext: &str, func: &str, title: &str) {
    w.write_message(StudioCommand::Ext(ExtCmd::Run {
        ext: ext.into(),
        func: func.into(),
        title: title.into(),
    }));
}

fn event(w: &mut World, ext: &str, func: &str, arg: Arg) {
    w.write_message(StudioCommand::Ext(ExtCmd::Event {
        ext: ext.into(),
        func: func.into(),
        arg,
        input: false,
    }));
}

fn pointer(w: &mut World, kind: &str, x: f32, z: f32, alt: bool) {
    w.write_message(StudioCommand::Ext(ExtCmd::Pointer {
        kind: kind.into(),
        button: 0,
        at: [x, 0.0, z],
        hit: true,
        handle: String::new(),
        mods: [false, false, alt],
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

fn timeline(w: &World) -> usize {
    session(w).timeline().len()
}

fn pkgs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages")
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_default()
}

/// The project as it was found: nothing installed, no lock, no entry.
fn clean(w: &World, root: &Path, id: &str) -> bool {
    installed(w).is_empty()
        && !root.join("prism.lock").exists()
        && !read(root, "Prism.toml").contains(id)
}

fn undo_project(w: &mut World) {
    w.write_message(StudioCommand::History(HistoryCmd::UndoProject));
}

fn redo_project(w: &mut World) {
    w.write_message(StudioCommand::History(HistoryCmd::RedoProject));
}

fn install(w: &mut World, id: &str) {
    m(
        w,
        MarketCmd::Install {
            id: id.into(),
            version: None,
        },
    );
}

fn palette_titles(w: &mut World) -> Vec<String> {
    crate::ext_ui::commands_of(w)
        .into_iter()
        .map(|c| c.title)
        .collect()
}

/// The cells text of the first `TileLayer` of the saved scene.
fn cells(root: &Path) -> String {
    let text = read(root, SCENE);
    match text.find("cells: \"") {
        Some(i) => text[i + 8..].split('"').next().unwrap_or("").to_string(),
        None => String::new(),
    }
}

fn mat_path(name: &str) -> String {
    format!("packages/prism_material_pack/materials/{name}.mat.ron")
}

fn slot_of(w: &World, name: &str) -> Option<Slot> {
    let plan = session(w).preview_plan(&mat_path(name))?;
    w.resource::<ThumbCache>().get(&plan.key).cloned()
}

/// `(ready, failed, pending)` among the thumbnails of the pack.
fn thumbs(w: &World) -> (usize, usize, usize) {
    let (mut ready, mut failed, mut pending) = (0, 0, 0);
    for name in MATERIALS {
        match slot_of(w, name) {
            Some(Slot::Ready(_)) => ready += 1,
            Some(Slot::Failed(_)) => failed += 1,
            _ => pending += 1,
        }
    }
    (ready, failed, pending)
}

/// Asks for the thumbnail of each material of the pack that has no slot yet.
fn ask_thumbs(w: &mut World) {
    w.resource_scope(|w: &mut World, mut cache: Mut<ThumbCache>| {
        let plans: Vec<_> = MATERIALS
            .iter()
            .filter_map(|n| session(w).preview_plan(&mat_path(n)))
            .collect();
        let mut studio = w.resource_mut::<Studio>();
        for plan in plans {
            cache.pinned.insert(plan.key.clone());
            if cache.get(&plan.key).is_none() {
                crate::assets_ui::request_plan(&mut studio, &mut cache, &plan);
            }
        }
    });
}

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();

    // ---- publish, the scene ----------------------------------------------------------------------
    {
        let root = root.clone();
        p.act(
            2,
            "K5: publish the four packages into a temporary registry",
            move |w, r| {
                for id in [ARRAY, DUNGEON, PACK, TILES] {
                    let done = publish(&pkgs().join(id));
                    r.ok(done.is_ok(), format!("{id} is published ({done:?})"));
                }
                let _ = fs::write(root.join(SCENE), SCENE_TEXT);
                w.write_message(StudioCommand::OpenDocument {
                    rel: SCENE.into(),
                    line: None,
                });
            },
        );
    }
    p.until("K5: the scene is open", 40, |w| {
        studio(w).scene.current.as_deref() == Some(SCENE) && studio(w).scene.scene.is_some()
    });
    p.act(
        4,
        "K5: the built-in Array tool is gone from the Studio",
        |w, r| {
            let cmds = palette_titles(w);
            r.ok(
                !cmds.iter().any(|c| c.starts_with("Array")),
                format!("no Array command without the package ({cmds:?})"),
            );
            r.ok(installed(w).is_empty(), "no package is installed");
        },
    );

    // ---- array tool -----------------------------------------------------------------------------------
    p.act(
        2,
        "K5/array: install from the Marketplace and select the gem",
        |w, _| {
            install(w, ARRAY);
            scmd(
                w,
                crate::scene_model::SceneCmd::Select {
                    id: "gem".into(),
                    extend: false,
                    range: false,
                },
            );
        },
    );
    idle(p, "K5/array: the install finished");
    p.until("K5/array: the extension is active", 20, |w| {
        active(w, ARRAY)
    });
    p.act(
        4,
        "K5/array: its command is in the palette; open the panel",
        |w, r| {
            let cmds = palette_titles(w);
            r.ok(
                cmds.iter().any(|c| c.starts_with("Array")),
                format!("the package brings Array back ({cmds:?})"),
            );
            w.insert_resource(Mark(timeline(w)));
            run_fn(w, ARRAY, "main::open_array", "Array...");
        },
    );
    p.until(
        "K5/array: the tool is on and the preview is drawn",
        20,
        |w| st(w).tool == Some((ARRAY.into(), "array".into())) && !st(w).gizmos.is_empty(),
    );
    p.act(4, "K5/array: Cancel leaves the scene alone", |w, r| {
        r.ok(
            names(w) == vec!["Gem".to_string()],
            format!("the preview made nothing ({:?})", names(w)),
        );
        run_fn(w, ARRAY, "main::cancel", "Array: cancel");
    });
    p.act(8, "K5/array: cancelled", |w, r| {
        r.ok(
            st(w).tool.is_none() && st(w).gizmos.is_empty(),
            "the tool and its preview are gone",
        );
        r.ok(
            names(w) == vec!["Gem".to_string()] && timeline(w) == w.resource::<Mark>().0,
            "no entity, no undo step",
        );
        run_fn(w, ARRAY, "main::open_array", "Array...");
    });
    p.act(6, "K5/array: Apply", |w, _| {
        run_fn(w, ARRAY, "main::apply", "Array");
    });
    p.act(10, "K5/array: the copies are one undo step", |w, r| {
        let n = names(w).len();
        r.ok(
            n == 12 || n == 13,
            format!("a 3 x 4 grid of copies ({n} entities)"),
        );
        r.ok(
            timeline(w) == w.resource::<Mark>().0 + 1,
            format!(
                "one undo step ({} -> {})",
                w.resource::<Mark>().0,
                timeline(w)
            ),
        );
        r.ok(st(w).tool.is_none(), "Apply puts the tool away");
        w.write_message(StudioCommand::Undo);
    });
    {
        let root = root.clone();
        p.act(
            8,
            "K5/array: undo takes them all back; publish 1.1.1",
            move |w, r| {
                r.ok(
                    names(w) == vec!["Gem".to_string()],
                    format!("one Cmd+Z restores the scene ({:?})", names(w)),
                );
                // a newer version in the registry: a copy of the package with a bumped version
                let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
                let copy = tmp.join("src-array-bumped");
                let _ = fs::remove_dir_all(&copy);
                super::volley::copy_dir(&pkgs().join(ARRAY), &copy);
                let toml = read(&copy, "package.toml")
                    .replace("version = \"1.1.0\"", "version = \"1.1.1\"");
                let _ = fs::write(copy.join("package.toml"), toml);
                let _ = fs::write(
                    copy.join("CHANGELOG.md"),
                    "# Changelog\n\n## 1.1.1\n\n- A fix.\n\n## 1.1.0\n\n- Parity.\n",
                );
                r.ok(publish(&copy).is_ok(), "1.1.1 is published");
                m(w, MarketCmd::Update(Some(ARRAY.into())));
            },
        );
    }
    idle(p, "K5/array: updated");
    p.act(8, "K5/array: the update moved the lock; remove", |w, r| {
        r.ok(
            installed(w) == vec![format!("{ARRAY} 1.1.1")],
            format!("updated to 1.1.1 ({:?})", installed(w)),
        );
        r.ok(active(w, ARRAY), "the extension runs the new version");
        m(w, MarketCmd::Remove(ARRAY.into()));
    });
    idle(p, "K5/array: removed");
    {
        let root = root.clone();
        p.act(
            8,
            "K5/array: uninstalled, the project is clean",
            move |w, r| {
                r.ok(
                    clean(w, &root, ARRAY),
                    format!("clean ({:?})", installed(w)),
                );
                r.ok(!active(w, ARRAY), "the extension is stopped");
                let cmds = palette_titles(w);
                r.ok(
                    !cmds.iter().any(|c| c.starts_with("Array")),
                    "and its command is gone",
                );
            },
        );
    }

    // ---- dungeon generator ---------------------------------------------------------------------------
    p.act(2, "K5/dungeon: install", |w, _| install(w, DUNGEON));
    idle(p, "K5/dungeon: the install finished");
    p.until("K5/dungeon: the extension is active", 20, |w| {
        active(w, DUNGEON)
    });
    p.act(2, "K5/dungeon: open the form", |w, _| {
        w.write_message(StudioCommand::Ext(ExtCmd::Generate {
            ext: DUNGEON.into(),
            id: "dungeon".into(),
        }));
    });
    p.act(
        6,
        "K5/dungeon: the form has its parameters; Generate",
        |w, r| {
            let n = st(w).form.as_ref().map_or(0, |f| f.generator.params.len());
            r.ok(n == 10, format!("the form has the ten parameters ({n})"));
            w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Set(
                "seed".into(),
                Arg::Num(11.0),
            ))));
            w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Set(
                "name".into(),
                Arg::Text("scenes/k5dungeon".into()),
            ))));
            w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Run)));
        },
    );
    {
        let root = root.clone();
        p.until("K5/dungeon: the scene file exists", 30, move |_| {
            root.join("assets/scenes/k5dungeon.scene.ron").exists()
        });
    }
    {
        let root = root.clone();
        p.act(8, "K5/dungeon: a dungeon, one project step", move |w, r| {
            let text = read(&root, "assets/scenes/k5dungeon.scene.ron");
            r.ok(
                text.contains("name: \"Floor\"") && text.contains("name: \"Wall\""),
                format!("floors and walls ({} bytes)", text.len()),
            );
            r.ok(
                text.contains("PrimitiveMesh") && !text.contains("pkg://"),
                "plain coloured blocks: no shader, no package path",
            );
            r.ok(st(w).form.is_none(), "the form closed");
            r.ok(
                session(w).project_undo().undo_label() == Some("Generate dungeon"),
                format!(
                    "one project step ({:?})",
                    session(w).project_undo().undo_label()
                ),
            );
            undo_project(w);
        });
    }
    {
        let root = root.clone();
        p.until("K5/dungeon: undo took the file away", 20, move |_| {
            !root.join("assets/scenes/k5dungeon.scene.ron").exists()
        });
    }
    p.act(2, "K5/dungeon: redo brings it back", |w, _| {
        redo_project(w);
    });
    {
        let root = root.clone();
        p.until("K5/dungeon: redo wrote it again", 20, move |_| {
            root.join("assets/scenes/k5dungeon.scene.ron").exists()
        });
    }
    // the Prototype grid look: the package's own shader materials, copied into the project
    {
        let root = root.clone();
        p.act(
            4,
            "K5/dungeon: its materials are files of the project, with an origin",
            move |w, r| {
                let dir = root.join("assets/packages/prism_dungeon_gen/materials");
                for f in [
                    "dungeon_grid.wesl",
                    "grid.mat.ron",
                    "grid_floor.mat.ron",
                    "grid_wall.mat.ron",
                    "grid_pillar.mat.ron",
                ] {
                    r.ok(dir.join(f).is_file(), format!("{f} is in the project"));
                }
                let cat = read(&root, "assets/catalog.ron");
                r.ok(
                    cat.contains("packages/prism_dungeon_gen/materials/grid_floor.mat.ron")
                        && cat.contains("package: \"prism.dungeon-gen\""),
                    "catalog.ron tracks them with their origin",
                );
                let wesl = read(
                    &root,
                    "assets/packages/prism_dungeon_gen/materials/grid.mat.ron",
                );
                r.ok(
                    wesl.contains(
                        "shader: \"packages/prism_dungeon_gen/materials/dungeon_grid.wesl\"",
                    ),
                    "the material names its shader by the project path (a valid WESL module path)",
                );
                w.write_message(StudioCommand::Ext(ExtCmd::Generate {
                    ext: DUNGEON.into(),
                    id: "dungeon".into(),
                }));
            },
        );
    }
    p.act(6, "K5/dungeon: the grid look; Generate", |w, _| {
        w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Set(
            "look".into(),
            Arg::Num(5.0),
        ))));
        w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Set(
            "name".into(),
            Arg::Text("scenes/k5grid".into()),
        ))));
        w.write_message(StudioCommand::Ext(ExtCmd::Gen(GenEvent::Run)));
    });
    {
        let root = root.clone();
        p.until("K5/dungeon: the grid scene exists", 30, move |_| {
            root.join("assets/scenes/k5grid.scene.ron").exists()
        });
    }
    {
        let root = root.clone();
        p.act(
            8,
            "K5/dungeon: the blocks name the package's materials",
            move |_, r| {
                let text = read(&root, "assets/scenes/k5grid.scene.ron");
                r.ok(
                    text.contains("DynamicMaterial3d")
                        && text.contains("packages/prism_dungeon_gen/materials/grid_floor.mat.ron")
                        && text.contains("packages/prism_dungeon_gen/materials/grid_wall.mat.ron")
                        && !text.contains("pkg://"),
                    "floor and walls carry the package's grid materials, by project path",
                );
                let report = prism_studio_core::check::check_path(
                    &root,
                    &prism_studio_core::kind::KindRegistry::builtin(),
                );
                let bad: Vec<&str> = report
                    .problems
                    .iter()
                    .filter(|p| p.message.contains("k5grid") || p.message.contains("grid_"))
                    .map(|p| p.message.as_str())
                    .collect();
                r.ok(
                    bad.is_empty(),
                    format!("`prism check` finds the materials and the shader ({bad:?})"),
                );
            },
        );
    }
    p.act(2, "K5/dungeon: uninstall", |w, _| {
        m(w, MarketCmd::Remove(DUNGEON.into()));
    });
    idle(p, "K5/dungeon: removed");
    {
        let root = root.clone();
        p.act(8, "K5/dungeon: the project is clean", move |w, r| {
            r.ok(
                clean(w, &root, DUNGEON),
                format!("clean ({:?})", installed(w)),
            );
            r.ok(
                root.join("assets/scenes/k5dungeon.scene.ron").exists(),
                "the generated scene is the person's file and stays",
            );
            r.ok(
                !root.join("assets/packages").exists(),
                "the package's materials went with it, and the folder is gone",
            );
            let _ = fs::remove_file(root.join("assets/scenes/k5dungeon.scene.ron"));
            let _ = fs::remove_file(root.join("assets/scenes/k5grid.scene.ron"));
        });
    }

    // ---- material pack ------------------------------------------------------------------------------------
    p.act(2, "K5/materials: install", |w, _| {
        w.insert_resource(Mark(timeline(w)));
        install(w, PACK);
    });
    idle(p, "K5/materials: the install finished");
    {
        let root = root.clone();
        p.act(
            8,
            "K5/materials: twelve materials and two shaders in the project",
            move |w, r| {
                let have = MATERIALS
                    .iter()
                    .filter(|n| {
                        root.join(format!("assets/packages/prism_material_pack/materials/{n}.mat.ron"))
                            .is_file()
                    })
                    .count();
                r.ok(
                    have == 12,
                    format!("{have} of 12 materials are files of the project"),
                );
                r.ok(
                    root.join("assets/packages/prism_material_pack/materials/pack_pbr.wesl")
                        .is_file()
                        && root
                            .join("assets/packages/prism_material_pack/materials/pack_stone.wesl")
                            .is_file(),
                    "the shaders are project files (in assets/packages/<id>/, a valid shader module path)",
                );
                r.ok(
                    installed(w) == vec![format!("{PACK} 1.1.0")],
                    format!("installed ({:?})", installed(w)),
                );
            },
        );
    }
    p.act(2, "K5/materials: ask for the thumbnails", |w, _| {
        let blank = w.resource::<crate::previews::Previews>().stats.blank;
        w.insert_resource(Blank(blank));
        ask_thumbs(w);
    });
    p.until("K5/materials: every thumbnail is finished", 90, |w| {
        ask_thumbs(w);
        thumbs(w).2 == 0
    });
    p.act(6, "K5/materials: the thumbnails are pictures", |w, r| {
        let (ready, failed, _) = thumbs(w);
        r.ok(
            failed == 0 && ready == 12,
            format!("{ready} of 12 thumbnails ready, {failed} failed"),
        );
        let blank = w.resource::<crate::previews::Previews>().stats.blank;
        r.ok(
            blank == w.resource::<Blank>().0,
            format!(
                "none of the renders came out blank ({} new blank, a locked screen draws nothing)",
                blank - w.resource::<Blank>().0
            ),
        );
    });
    {
        let root = root.clone();
        p.act(
            4,
            "K5/materials: a scene uses one, `prism check` is clean",
            move |_, r| {
                let text = SCENE_TEXT.replace(
                    "\"Transform\": ( translation: (0.0, 0.0, 0.0) ) }",
                    "\"Transform\": ( translation: (0.0, 0.0, 0.0) ), \"PrimitiveMesh\": ( shape: Sphere(radius: 0.5) ), \"MeshMaterial\": ( material: \"packages/prism_material_pack/materials/gold.mat.ron\" ) }",
                );
                let _ = fs::write(root.join(SCENE), text);
                let report = prism_studio_core::check::check_path(
                    &root,
                    &prism_studio_core::kind::KindRegistry::builtin(),
                );
                let bad: Vec<&str> = report
                    .problems
                    .iter()
                    .filter(|p| p.message.contains("prism_material_pack"))
                    .map(|p| p.message.as_str())
                    .collect();
                r.ok(
                    bad.is_empty(),
                    format!("nothing is wrong with the pack's files ({bad:?})"),
                );
            },
        );
    }
    p.act(
        2,
        "K5/materials: Undo project takes the pack away",
        |w, _| {
            undo_project(w);
        },
    );
    {
        let root = root.clone();
        p.until("K5/materials: undone: no file, no entry", 30, move |w| {
            !root
                .join("assets/packages/prism_material_pack/materials")
                .exists()
                && installed(w).is_empty()
        });
    }
    p.act(2, "K5/materials: redo", |w, _| redo_project(w));
    {
        let root = root.clone();
        p.until("K5/materials: redone: the files are back", 30, move |w| {
            root.join("assets/packages/prism_material_pack/materials/gold.mat.ron")
                .is_file()
                && installed(w).len() == 1
        });
    }
    {
        let root = root.clone();
        p.act(2, "K5/materials: edit one, then uninstall", move |w, _| {
            let f = root.join("assets/packages/prism_material_pack/materials/gold.mat.ron");
            let text = fs::read_to_string(&f).unwrap_or_default();
            let _ = fs::write(&f, format!("{text}// my own edit\n"));
            m(w, MarketCmd::Remove(PACK.into()));
        });
    }
    idle(p, "K5/materials: removed");
    {
        let root = root.clone();
        p.act(
            8,
            "K5/materials: only the edited file stays",
            move |w, r| {
                let left: Vec<String> =
                    fs::read_dir(root.join("assets/packages/prism_material_pack/materials"))
                        .map(|d| {
                            d.flatten()
                                .map(|e| e.file_name().to_string_lossy().to_string())
                                .collect()
                        })
                        .unwrap_or_default();
                r.ok(
                    left == vec!["gold.mat.ron".to_string()],
                    format!("the person's edit is kept, the rest is gone ({left:?})"),
                );
                r.ok(clean(w, &root, PACK), format!("clean ({:?})", installed(w)));
                let _ =
                    fs::remove_dir_all(root.join("assets/packages/prism_material_pack/materials"));
            },
        );
    }

    // ---- tile map -----------------------------------------------------------------------------------------
    {
        let root = root.clone();
        p.act(2, "K5/tilemap: a fresh scene, then install", move |w, _| {
            let _ = fs::write(root.join(SCENE), SCENE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: SCENE.into(),
                line: None,
            });
            // the question is a button of the Marketplace panel: it has to be open
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.marketplace".into(),
            )));
            install(w, TILES);
        });
    }
    p.until("K5/tilemap: it asks before running native code", 30, |w| {
        studio(w).market.confirm.is_some()
            && sending(w, |c| {
                matches!(c, StudioCommand::Market(MarketCmd::Confirm))
            })
            .is_some()
    });
    p.act(
        4,
        "K5/tilemap: the question names the crate; yes",
        |w, r| {
            let said = studio(w)
                .market
                .confirm
                .as_ref()
                .map(|q| q.lines.join("\n"))
                .unwrap_or_default();
            r.ok(
                said.contains("runs native code in your game") && said.contains("prism_tilemap"),
                format!("it says native code and which crate ({said:?})"),
            );
            r.ok(
                installed(w).is_empty(),
                "nothing is installed before the yes",
            );
            w.write_message(StudioCommand::Market(MarketCmd::Confirm));
        },
    );
    idle(p, "K5/tilemap: the install finished");
    p.until("K5/tilemap: the extension is active", 20, |w| {
        active(w, TILES)
    });
    {
        let root = root.clone();
        p.act(
            4,
            "K5/tilemap: installed; the generated crate is in the project",
            move |w, r| {
                r.ok(
                    installed(w) == vec![format!("{TILES} 1.0.0")],
                    format!("installed ({:?})", installed(w)),
                );
                r.ok(
                    read(&root, ".prism/gen/prism_packages/Cargo.toml").contains("prism_tilemap"),
                    "the generated prism_packages crate depends on prism_tilemap",
                );
                run_fn(w, TILES, "main::add_map", "Tile map");
            },
        );
    }
    p.until("K5/tilemap: a map with a layer is in the scene", 20, |w| {
        names(w).iter().any(|n| n == "Tile map") && names(w).iter().any(|n| n == "Layer 0")
    });
    p.act(4, "K5/tilemap: the tool and the panel are on", |w, r| {
        r.ok(
            st(w).tool == Some((TILES.into(), "tilemap".into())),
            "the Tile map tool is active",
        );
        event(w, TILES, "main::set_tile", Arg::Num(1.0));
    });
    p.act(4, "K5/tilemap: paint a row of walls", |w, _| {
        w.insert_resource(Mark(timeline(w)));
        pointer(w, "down", 0.5, 0.5, false);
        pointer(w, "move", 3.5, 0.5, false);
        pointer(w, "up", 3.5, 0.5, false);
    });
    {
        let root = root.clone();
        p.act(10, "K5/tilemap: one stroke, one undo step", move |w, r| {
            r.ok(
                studio(w)
                    .scene
                    .source
                    .as_ref()
                    .is_some_and(|s| format!("{s:?}").contains("0,0,1;1,0,1;2,0,1;3,0,1")),
                format!("four wall cells are in the scene ({:?})", cells(&root)),
            );
            r.ok(
                timeline(w) == w.resource::<Mark>().0 + 1,
                format!(
                    "one undo step ({} -> {})",
                    w.resource::<Mark>().0,
                    timeline(w)
                ),
            );
            r.ok(
                !st(w).overlay.is_empty(),
                format!(
                    "the tiles are drawn over the viewport ({} gizmos)",
                    st(w).overlay.len()
                ),
            );
            w.write_message(StudioCommand::Undo);
        });
    }
    p.act(8, "K5/tilemap: undo takes the stroke back", |w, r| {
        r.ok(
            !studio(w)
                .scene
                .source
                .as_ref()
                .is_some_and(|s| format!("{s:?}").contains("0,0,1;")),
            "the cells are gone again",
        );
        w.write_message(StudioCommand::Redo);
    });
    p.act(6, "K5/tilemap: redo, then Alt erases one cell", |w, _| {
        pointer(w, "down", 1.5, 0.5, true);
        pointer(w, "up", 1.5, 0.5, true);
    });
    p.act(10, "K5/tilemap: the middle cell is gone", |w, r| {
        r.ok(
            studio(w)
                .scene
                .source
                .as_ref()
                .is_some_and(|s| format!("{s:?}").contains("0,0,1;2,0,1;3,0,1")),
            "Alt erased the cell under the pointer",
        );
        event(w, TILES, "main::set_tool", Arg::Num(3.0));
        event(w, TILES, "main::set_tile", Arg::Num(0.0));
    });
    p.act(4, "K5/tilemap: fill an empty area (bounded)", |w, _| {
        pointer(w, "down", 8.5, 8.5, false);
        pointer(w, "up", 8.5, 8.5, false);
    });
    p.act(
        10,
        "K5/tilemap: the fill is a window, not the plane; add a layer",
        |w, r| {
            let n = studio(w).scene.source.as_ref().map_or(0, |s| {
                format!("{s:?}").matches(",0;").count() + format!("{s:?}").matches(",0\"").count()
            });
            r.ok(n > 100, format!("the fill covered cells ({n} floor cells)"));
            run_fn(w, TILES, "main::add_layer", "Add layer");
        },
    );
    p.until("K5/tilemap: a second layer", 20, |w| {
        names(w).iter().any(|n| n == "Layer 1")
    });
    p.act(2, "K5/tilemap: remove the package", |w, _| {
        m(w, MarketCmd::Remove(TILES.into()));
    });
    idle(p, "K5/tilemap: removed");
    {
        let root = root.clone();
        p.act(
            8,
            "K5/tilemap: uninstalled, the project is clean",
            move |w, r| {
                r.ok(
                    clean(w, &root, TILES),
                    format!("clean ({:?})", installed(w)),
                );
                r.ok(!active(w, TILES), "the extension is stopped");
                r.ok(
                    !read(&root, ".prism/gen/prism_packages/Cargo.toml").contains("prism_tilemap"),
                    "the generated crate no longer depends on it",
                );
                let _ = fs::remove_dir_all(root.join("assets/tiles"));
            },
        );
    }
}
