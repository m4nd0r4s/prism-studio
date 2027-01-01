//! The scripted check of **integration fixes (I1)**: the real Studio window plays the real Volley
//! (built with its `studio` feature) and what the user sees in play mode is checked against it.

use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::picking::backend::HitData;
use bevy::picking::events::{Pointer, PointerClick, PointerDragDrop};
use bevy::picking::pointer::PointerButton;
use bevy::picking::pointer::{Location, PointerId};
use prism_studio_core::embed::EmbedStatus;
use prism_studio_core::play::PlayState;

use super::volley::{copy_dir, find};
use super::*;
use crate::browser::AssetCmd;
use crate::game_view::GameView;
use crate::play_ui::LiveCmd;
use crate::scene_model::SceneCmd;

const CS: &[KeyCode] = &[KeyCode::ControlLeft, KeyCode::ShiftLeft];
static HIDDEN_BASE: AtomicUsize = AtomicUsize::new(0);

/// A mouse pointer on the primary window, for the events a check triggers.
fn pointer(w: &mut World) -> Pointer {
    let primary = w
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(w)
        .unwrap();
    let target = bevy::camera::NormalizedRenderTarget::Window(
        bevy::window::WindowRef::Primary
            .normalize(Some(primary))
            .unwrap(),
    );
    Pointer::new(
        PointerId::Mouse,
        Location {
            target,
            position: Vec2::ZERO,
        },
    )
}

/// Drops the asset drag on each of `targets`, as the mouse would (the observers decide).
fn drop_on(w: &mut World, targets: Vec<Entity>) {
    for e in targets {
        let p = pointer(w);
        w.trigger(PointerDragDrop {
            entity: e,
            pointer: p,
            button: PointerButton::Primary,
            dropped: Entity::PLACEHOLDER,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        });
    }
}

fn texts_of(w: &mut World, text: &str) -> Vec<Entity> {
    w.query::<(Entity, &Text)>()
        .iter(w)
        .filter(|(_, t)| t.0 == text)
        .map(|(e, _)| e)
        .collect()
}

fn exe() -> Option<PathBuf> {
    super::volley_exe()
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, tmp: &Path) {
    let (Some(src), Some(exe)) = (find(), exe()) else {
        p.act(1, "no Volley build with the studio feature", |_, r| {
            r.ok(true, "no Volley binary: I1's scenario is skipped");
        });
        return;
    };
    let real = std::env::var_os("PRISM_STUDIO_I1_REAL").is_some();
    let dir = if real { src.clone() } else { tmp.join("i1") };
    if real {
        let src = src.clone();
        p.act(
            1,
            "I1 (real): the build goes to Volley's own target",
            move |w, _| {
                // SAFETY: a check step runs on the main thread between frames; nothing reads the
                // environment concurrently
                unsafe { std::env::set_var("CARGO_TARGET_DIR", src.join("target")) };
                // the check expects the game, not its menu (an earlier scenario, K3, clears this)
                unsafe { std::env::set_var("VOLLEY_NO_MENU", "1") };
                w.write_message(StudioCommand::OpenProject(src.clone()));
            },
        );
    } else {
        let dir = dir.clone();
        p.act(2, "I1: open a copy of Volley", move |w, _| {
            copy_dir(&src.join("assets"), &dir.join("assets"));
            copy_dir(&src.join("scripts"), &dir.join("scripts"));
            super::volley::copy_manifests(&src, &dir);
            let _ = fs::write(
                dir.join("Cargo.toml"),
                "[package]\nname = \"volley\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            );
            let _ = fs::create_dir_all(dir.join(".prism"));
            let _ = fs::write(
                dir.join(".prism/last_good_build.json"),
                serde_json::json!({"exe": exe, "linked": true, "at": 1}).to_string(),
            );
            // the check expects the game, not its menu (an earlier scenario, K3, clears this)
            unsafe { std::env::set_var("VOLLEY_NO_MENU", "1") };
            w.write_message(StudioCommand::OpenProject(dir.clone()));
        });
    }
    p.until("the project", 60, |w| {
        studio(w).is_open() && page_ready(w, crate::pages::ASSETS)
    });
    p.keys(CS, KeyCode::KeyA, 2);
    p.until("the Assets page", 10, |w| {
        page_ready(w, crate::pages::ASSETS)
    });
    p.act(6, "item 4: the scripts are assets", |w, r| {
        let chips = crate::browser::chip_kinds(&studio(w).browser);
        let n = chips
            .iter()
            .find(|(k, _)| *k == prism_studio_core::kind::kinds::SCRIPT)
            .map_or(0, |c| c.1);
        r.ok(
            n >= 5,
            format!("the Assets filter has a Script chip with a count ({n})"),
        );
        // (the kind chips are in the Type menu since UX1b: the count is the Script chip's)
        acmd(w, AssetCmd::GoTo("scripts".into()));
    });
    p.act(6, "item 4: the script rows", |w, r| {
        let rows = rows(w);
        r.ok(
            rows.contains(&"scripts/ship.gobo".to_string()),
            format!("scripts/ship.gobo is listed ({} rows)", rows.len()),
        );
        acmd(w, AssetCmd::Open("scripts/ship.gobo".into()));
    });
    p.until("double-click opens the script editor", 30, |w| {
        studio(w).view.mode == crate::model::ViewMode::Script
            && studio(w)
                .session()
                .and_then(|s| s.docs().active().map(str::to_string))
                .as_deref()
                == Some("scripts/ship.gobo")
    });
    // (not in the user's real Volley: the check writes a script)
    if !real {
        p.act(2, "item 4: + Script", |w, r| {
            r.ok(
                crate::play_ui::support::text_on_screen(w, "Script"),
                "the toolbar has a + Script button",
            );
            acmd(w, AssetCmd::NewScript);
        });
        name_prompt(p, "drifter");
        p.keys(&[], KeyCode::Enter, 2);
        {
            let dir = dir.clone();
            p.act(8, "the new script", move |w, r| {
                let text = fs::read_to_string(dir.join("scripts/drifter.gobo")).unwrap_or_default();
                r.ok(
                    text.contains("struct Drifter") && text.contains("@behaviour"),
                    "+ Script writes a behaviour named after the file into the scripts folder",
                );
                let cat = fs::read_to_string(dir.join("assets/catalog.ron")).unwrap_or_default();
                r.ok(
                    cat.contains("scripts/drifter.gobo") && cat.contains("Script"),
                    "and tracks it in the catalog",
                );
                r.ok(
                    rows(w).contains(&"scripts/drifter.gobo".to_string()),
                    "the browser lists it",
                );
            });
        }
        p.until("it opens and analyses clean", 40, |w| {
            studio(w).scripts.report("scripts/drifter.gobo").is_some()
        });
        p.act(4, "item 4: the template is a valid behaviour", |w, r| {
            let s = studio(w);
            let errors = s.scripts.report("scripts/drifter.gobo").map_or(99, |r| {
                r.diagnostics
                    .iter()
                    .filter(|d| d.severity == prism_studio_core::script::Sev::Error)
                    .count()
            });
            r.ok(
                errors == 0,
                format!("the new script has no errors ({errors})"),
            );
            r.ok(
                s.scripts.table.behaviour("drifter::Drifter").is_some(),
                "and Details can offer it as a component (drifter::Drifter)",
            );
        });
    }
    if !real {
        let ship = "assets/prefabs/ship.prefab.ron";
        p.act(2, "item 5: open the Ship prefab", move |w, _| {
            w.write_message(StudioCommand::OpenDocument {
                rel: ship.into(),
                line: None,
            });
        });
        p.keys(CS, KeyCode::KeyH, 2);
        p.until("the prefab in the Hierarchy", 20, move |w| {
            page_ready(w, crate::pages::HIERARCHY)
                && studio(w).scene.current.as_deref() == Some(ship)
                && !texts_of(w, "Ship").is_empty()
        });
        p.act(4, "item 5: Add component offers the scripts", |w, r| {
            scmd(
                w,
                SceneCmd::Select {
                    id: "ship".into(),
                    extend: false,
                    range: false,
                },
            );
            r.ok(
                crate::details_ui::add_choice(w, "ship::Ship").is_some()
                    && crate::details_ui::add_choice(w, "drifter::Drifter").is_some(),
                "Add component lists the project's behaviours (ship::Ship, drifter::Drifter)",
            );
            // Volley's ship prefab already carries its behaviour: it is the scene's, not the game's
            r.ok(
                scene_text(w).contains("ship::Ship"),
                "Volley's Ship prefab has the `ship::Ship` behaviour in the file",
            );
        });
        p.until("the behaviour is a component", 20, |w| {
            crate::details_ui::view(w).is_some_and(|v| {
                v.comps
                    .iter()
                    .any(|c| c.short == "Ship" && c.script.is_some())
            })
        });
        p.act(6, "item 5: Details shows the script", |w, r| {
            r.ok(
                scene_text(w).contains("ship::Ship"),
                "the scene file has the behaviour",
            );
            r.ok(
                crate::play_ui::support::text_on_screen(w, "ship.gobo:"),
                "Details shows the script (ship.gobo:<line>) in the component's header",
            );
            crate::details_ui::component_choice(w, "ship::Ship", "edit_script");
        });
        p.until("Edit script opens the script", 20, |w| {
            studio(w).view.mode == crate::model::ViewMode::Script
                && studio(w)
                    .session()
                    .and_then(|s| s.docs().active().map(str::to_string))
                    .as_deref()
                    == Some("scripts/ship.gobo")
        });
        p.act(
            2,
            "item 5: back to the prefab, remove the behaviour",
            move |w, _| {
                w.write_message(StudioCommand::OpenDocument {
                    rel: ship.into(),
                    line: None,
                });
            },
        );
        p.until("the prefab again", 20, move |w| {
            studio(w).scene.current.as_deref() == Some(ship)
                && crate::details_ui::view(w)
                    .is_some_and(|v| v.comps.iter().any(|c| c.short == "Ship"))
        });
        p.act(4, "remove", |w, _| {
            crate::details_ui::component_choice(w, "ship::Ship", "remove");
        });
        p.until("removed", 20, |w| !scene_text(w).contains("ship::Ship"));
        // the script took the centre, and the Hierarchy comes back with the prefab
        p.until("the prefab's row in the Hierarchy", 20, |w| {
            page_ready(w, crate::pages::HIERARCHY) && crate::scene_ui::cell_of(w, "ship").is_some()
        });
        p.act(
            4,
            "item 5: drag ship.gobo onto the Hierarchy row",
            |w, _| {
                w.resource_mut::<Studio>().browser.drag = Some(vec!["scripts/ship.gobo".into()]);
                let row = crate::scene_ui::cell_of(w, "ship");
                drop_on(w, row.into_iter().collect());
                w.resource_mut::<Studio>().browser.drag = None;
            },
        );
        p.until("the drop attached it", 20, |w| {
            scene_text(w).contains("ship::Ship")
        });
        p.act(4, "item 5: drag drifter.gobo onto Details", |w, r| {
            r.ok(
                !crate::play_ui::support::text_on_screen(w, "Cannot drop here"),
                "a drop on a row stays on the row (it does not also hit the list)",
            );
            w.resource_mut::<Studio>().browser.drag = Some(vec!["scripts/drifter.gobo".into()]);
            let zones: Vec<Entity> = w
                .query_filtered::<Entity, With<crate::details_ui::ScriptDrop>>()
                .iter(w)
                .collect();
            drop_on(w, zones);
            w.resource_mut::<Studio>().browser.drag = None;
        });
        p.until("the Details drop attached it", 20, |w| {
            scene_text(w).contains("drifter::Drifter")
        });
        p.act(
            4,
            "item 5: both attached, undo takes the last away",
            |w, r| {
                let t = scene_text(w);
                r.ok(
                    t.contains("ship::Ship") && t.contains("drifter::Drifter"),
                    "dropping scripts on a row and on Details attaches the behaviours",
                );
                w.write_message(StudioCommand::Undo);
            },
        );
        p.until("undone", 20, |w| {
            !scene_text(w).contains("drifter::Drifter")
        });
        p.act(2, "item 5: leave the prefab", |w, r| {
            r.ok(
                scene_text(w).contains("ship::Ship"),
                "undo removed only the last attach",
            );
            w.write_message(StudioCommand::CloseDocument(None));
        });
        p.act(4, "item 5: discard the check's edits", |w, r| {
            r.ok(
                matches!(studio(w).prompts.front(), Some(Prompt::CloseDocument(_))),
                "closing the edited prefab asks to save",
            );
            w.write_message(StudioCommand::Answer(Answer::Discard));
        });
        p.until("the prefab is closed", 20, |w| studio(w).prompts.is_empty());
    }
    p.act(3, "the Game tab, then Play", |w, _| {
        w.write_message(StudioCommand::ShowGame);
    });
    p.act(4, "Play", move |w, _| {
        w.write_message(if real {
            StudioCommand::Play
        } else {
            StudioCommand::PlayLastGood
        });
    });
    // (a copy plays the build that is there: a minute is plenty, and a game that crashed or did not
    // build ends the wait at once instead of after the whole timeout)
    p.until(
        "the game streams or has ended",
        if real { 900 } else { 90 },
        |w| {
            let s = studio(w).session();
            let ended = s.is_some_and(|s| {
                matches!(
                    s.play().state(),
                    PlayState::BuildFailed { .. } | PlayState::Crashed { .. }
                )
            });
            ended
                || (s.is_some_and(|s| s.play().embed().status() == EmbedStatus::Streaming)
                    && w.resource::<GameView>().showing())
        },
    );
    p.act(1, "the game is streaming", |w, r| {
        let state = studio(w)
            .session()
            .map(|s| format!("{:?}", s.play().state()));
        r.ok(
            studio(w)
                .session()
                .is_some_and(|s| s.play().embed().status() == EmbedStatus::Streaming),
            format!("Play reached the streaming game (state {state:?})"),
        );
    });
    // the first frames of a starting game may be empty: the picture has to light up
    p.until("the Game tab shows a lit picture", 40, |w| {
        w.resource::<GameView>().lit > 0.2
    });
    p.act(4, "item 1: the Game tab shows the game", |w, r| {
        let lit = w.resource::<GameView>().lit;
        r.ok(
            lit > 0.2,
            format!(
                "the Game tab is not black ({:.0}% of the picture is lit)",
                lit * 100.0
            ),
        );
        let pid = studio(w).session().and_then(|s| s.play().pid());
        if let Some(n) = pid.and_then(super::s13::os_windows) {
            r.ok(n == 0, format!("the game owns no OS window ({n} listed)"));
        }
    });
    p.keys(CS, KeyCode::KeyH, 2);
    p.until("the Hierarchy page", 10, |w| {
        page_ready(w, crate::pages::HIERARCHY)
    });
    p.until("the running world is listed", 30, |w| {
        let s = studio(w);
        s.bound() && s.play_view.live_rows.len() > 20
    });
    p.act(30, "item 2: the Hierarchy", |w, r| {
        let s = studio(w);
        let total = s.play_view.live_rows.len();
        let names: Vec<String> = s
            .play_view
            .live_rows
            .iter()
            .map(|e| e.name.clone())
            .collect();
        r.ok(
            total > 20,
            format!("the running world is listed ({total} rows)"),
        );
        r.ok(
            !names.iter().any(|n| {
                n.starts_with("Entity ")
                    || n.starts_with("material:")
                    || n.starts_with("prism_particles")
                    || n.contains("Screenshot")
            }),
            "the engine's and the plugins' own entities are hidden by default",
        );
        r.ok(
            s.play_view.live_internal > 0,
            format!("and counted ({} hidden)", s.play_view.live_internal),
        );
        let header = format!("{} entities", s.play_view.live_total);
        r.ok(
            s.play_view.live_total == total && s.play_view.live_total > 0,
            "the header counts the rows the list shows",
        );
        r.ok(
            // a narrow panel shortens the text on screen; the whole of it is in `full`
            w.query::<&bevy_prism::inspector::widgets::kit::ellipsis::Ellipsis>()
                .iter(w)
                .any(|e| e.full.contains(&header)),
            format!("the header says '{header}' (not '0 entities')"),
        );
        let s = studio(w);
        let enemy = s.play_view.live_rows.iter().find(|e| e.name == "Enemy 1.1");
        r.ok(
            enemy.is_some_and(|e| {
                !e.runtime && e.origin.contains("enemy_0_0") && e.origin.contains("arena")
            }),
            format!(
                "a scene entity shows its scene and id ({:?})",
                enemy.map(|e| e.origin.clone())
            ),
        );
        r.ok(
            s.play_view
                .live_rows
                .iter()
                .any(|e| e.runtime && e.origin == "runtime"),
            "a runtime entity says so",
        );
    });
    // ---- G3+U1: the game's UI tree is a tree of named widgets with their ids -------------------
    p.act(4, "U1: the game's UI tree is in the Hierarchy", |w, r| {
        let s = studio(w);
        let rows = &s.play_view.live_rows;
        let at = |id: &str| rows.iter().position(|e| e.scene_id.as_deref() == Some(id));
        // the parent of a row is the nearest row above it that is less deep
        let parent =
            at("score").and_then(|i| rows[..i].iter().rposition(|e| e.depth < rows[i].depth));
        r.ok(
            ["score", "lives", "banner"]
                .iter()
                .all(|id| at(id).is_some()),
            format!(
                "the HUD's widgets are listed by their ids ({:?})",
                rows.iter()
                    .filter(|e| e.origin.contains("hud"))
                    .map(|e| (&e.name, &e.origin))
                    .collect::<Vec<_>>()
            ),
        );
        r.ok(
            parent.is_some_and(|p| rows[p].has_kids && rows[p].name.to_lowercase().contains("hud")),
            format!(
                "they are the children of the UI document's root, named for the document ({:?})",
                parent.map(|p| (rows[p].depth, &rows[p].name, &rows[p].origin))
            ),
        );
        r.ok(
            at("score").is_some_and(|i| rows[i].name == "Score" && !rows[i].runtime),
            "a widget has its name and is not a runtime-only entity",
        );
        let id = at("score").map(|i| rows[i].id);
        w.write_message(StudioCommand::Live(LiveCmd::Select(id)));
    });
    p.until("Details of the Score widget", 30, |w| {
        crate::details_ui::view(w)
            .is_some_and(|v| v.name == "Score" && v.comps.iter().any(|c| c.short == "UiWidget"))
    });
    p.act(6, "U1: Details shows the UI components", |w, r| {
        let v = crate::details_ui::view(w).unwrap();
        let shorts: Vec<&str> = v.comps.iter().map(|c| c.short.as_str()).collect();
        r.ok(
            ["UiWidget", "Node", "Text"]
                .iter()
                .all(|c| shorts.contains(c)),
            format!("Details lists UiWidget, Node and Text of the running widget ({shorts:?})"),
        );
    });
    p.act(4, "item 2: show the internal entities", |w, _| {
        HIDDEN_BASE.store(studio(w).play_view.live_rows.len(), Ordering::Relaxed);
        w.write_message(StudioCommand::Live(LiveCmd::ToggleInternal));
    });
    p.until("they show", 10, |w| {
        studio(w).play_view.show_internal
            && studio(w).play_view.live_rows.len() > HIDDEN_BASE.load(Ordering::Relaxed)
    });
    p.act(4, "item 2: and hide again", |w, r| {
        let s = studio(w);
        r.ok(
            s.play_view.live_rows.iter().any(|e| {
                e.name.starts_with("material:")
                    || e.name.contains("Screenshot")
                    || e.name.starts_with("prism_particles")
            }),
            "with the toggle on the internal entities are listed",
        );
        w.write_message(StudioCommand::Live(LiveCmd::ToggleInternal));
    });
    p.until("hidden again", 10, |w| {
        let v = &studio(w).play_view;
        !v.show_internal
            && v.live_internal > 0
            && !v.live_rows.iter().any(|e| e.name.starts_with("material:"))
    });
    // the list is virtual: it draws the rows that fit the panel (12 here), so the row is scrolled to
    p.act(2, "item 3: scroll the Enemy row into view", |w, _| {
        let idx = studio(w)
            .play_view
            .live_rows
            .iter()
            .position(|e| e.name == "Enemy 1.1");
        if let Some(i) = idx {
            crate::scene_ui::scroll_list_to(w, i);
        }
    });
    p.act(4, "item 3: the origin tag is on screen", |w, r| {
        r.ok(
            crate::play_ui::support::text_on_screen(w, "enemy_0_0"),
            "the origin tag is on screen next to the name",
        );
    });
    p.shot(shots, "i1_live_row");
    p.act(6, "item 3: click the Enemy row", |w, r| {
        let primary = w
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(w)
            .unwrap();
        let target = bevy::camera::NormalizedRenderTarget::Window(
            bevy::window::WindowRef::Primary
                .normalize(Some(primary))
                .unwrap(),
        );
        let texts: Vec<Entity> = w
            .query::<(
                Entity,
                &Text,
                Option<&bevy_prism::inspector::widgets::kit::ellipsis::Ellipsis>,
            )>()
            .iter(w)
            // (a narrow panel shortens the name on screen)
            .filter(|(_, t, full)| full.map_or(&t.0, |f| &f.full) == "Enemy 1.1")
            .map(|(e, ..)| e)
            .collect();
        let idx = studio(w)
            .play_view
            .live_rows
            .iter()
            .position(|e| e.name == "Enemy 1.1");
        let dbg = format!("row {idx:?}; {}", crate::scene_ui::list_debug(w));
        r.ok(
            !texts.is_empty(),
            format!("the Enemy 1.1 row is on screen ({dbg})"),
        );
        for e in texts {
            let pointer = Pointer::new(
                PointerId::Mouse,
                Location {
                    target: target.clone(),
                    position: Vec2::ZERO,
                },
            );
            let hit = HitData::new(Entity::PLACEHOLDER, 0.0, None, None);
            w.trigger(PointerClick {
                entity: e,
                pointer,
                button: PointerButton::Primary,
                hit,
                duration: Duration::from_millis(50),
                count: 1,
            });
        }
    });
    p.until("Details shows the running entity", 20, |w| {
        crate::details_ui::view(w).is_some_and(|v| v.name == "Enemy 1.1" && !v.comps.is_empty())
    });
    // (Properties shows the open script while one is the active document: show the entity)
    p.act(2, "item 3: Properties shows the live entity", |w, _| {
        w.write_message(StudioCommand::CloseDocument(None));
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.properties".into(),
        )));
    });
    // the panel rebuilds a frame after the view changes: wait for the pill and the origin
    p.until(
        "Details shows the LIVE pill and the entity's origin",
        20,
        |w| {
            crate::play_ui::support::text_on_screen(w, "LIVE")
                && crate::play_ui::support::text_on_screen(w, "enemy_0_0")
        },
    );
    p.act(10, "item 3: Details is live and editable", |w, r| {
        let v = crate::details_ui::view(w).unwrap();
        let shorts: Vec<&str> = v.comps.iter().map(|c| c.short.as_str()).collect();
        r.ok(
            shorts.contains(&"Transform"),
            "Details lists the live Transform",
        );
        r.ok(
            shorts.contains(&"Enemy"),
            "and the game's own Enemy component",
        );
        r.ok(
            crate::play_ui::support::text_on_screen(w, "LIVE")
                && crate::play_ui::support::text_on_screen(w, "enemy_0_0"),
            "with the LIVE pill and where the entity came from",
        );
        let id = studio(w)
            .session()
            .unwrap()
            .play()
            .selected_entity()
            .unwrap();
        w.write_message(StudioCommand::Live(LiveCmd::SetField {
            entity: id,
            comp: "bevy_transform::components::transform::Transform".into(),
            field: ".translation".into(),
            path: vec!["translation".into()],
            value: Some(serde_json::json!([1.0, 2.0, 3.0])),
            ron: "(1.0, 2.0, 3.0)".into(),
        }));
    });
    p.until("the edit is recorded", 20, |w| {
        !studio(w)
            .session()
            .unwrap()
            .play()
            .live_changes()
            .is_empty()
    });
    p.act(4, "item 3: the edit reached the game", |w, r| {
        let play = studio(w).session().unwrap().play();
        r.ok(
            play.live_changes()
                .iter()
                .any(|e| e.field.contains("translation")),
            "a live edit of Transform is listed as a change",
        );
    });
    // (Properties shows the open script while one is the active document, and is a dock panel: close
    // the script and show Properties, so it describes the running Ship)
    p.act(2, "item 5: Properties shows the live selection", |w, _| {
        w.write_message(StudioCommand::CloseDocument(None));
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.properties".into(),
        )));
    });
    p.act(4, "item 5: select the running Ship", |w, _| {
        let id = studio(w)
            .session()
            .unwrap()
            .play()
            .snapshot()
            .unwrap()
            .rows
            .iter()
            .find(|r| r.components.iter().any(|c| c == "Ship"))
            .map(|r| r.id);
        w.write_message(StudioCommand::Live(LiveCmd::Select(id)));
    });
    p.until("Details of the running Ship", 30, |w| {
        crate::details_ui::view(w).is_some_and(|v| {
            v.comps
                .iter()
                .any(|c| c.short == "Ship" && c.script.is_some())
        })
    });
    p.until("the script chip is on screen", 30, |w| {
        crate::play_ui::support::text_on_screen(w, "ship.gobo:")
    });
    p.act(10, "item 5: the live behaviour names its script", |w, r| {
        let v = crate::details_ui::view(w).unwrap();
        let site = v
            .comps
            .iter()
            .find(|c| c.short == "Ship")
            .and_then(|c| c.script.clone());
        r.ok(
            site.as_ref()
                .is_some_and(|s| s.rel == "scripts/ship.gobo" && s.line > 0),
            format!("a running entity shows its Gobo behaviour with the script ({site:?})"),
        );
        r.ok(
            crate::play_ui::support::text_on_screen(w, "ship.gobo:"),
            "and the script is on screen, one click from opening it",
        );
    });
    p.act(4, "the scene's behaviours run in Play", |w, r| {
        let snap = studio(w).session().unwrap().play().snapshot().unwrap();
        let has = |name: &str, comp: &str| {
            snap.rows
                .iter()
                .any(|r| r.name.as_deref() == Some(name) && r.components.iter().any(|c| c == comp))
        };
        r.ok(
            has("Director", "Director"),
            "Play: the scene's Director entity runs its `Director` behaviour (attached by the game from the scene)",
        );
        r.ok(
            has("Ship", "Ship"),
            "Play: the scene's Ship (a prefab instance) runs its `Ship` behaviour",
        );
    });
    p.shot(shots, "i1_game");
    p.act(2, "Stop with a live edit", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.act(6, "Keep or Discard", |w, r| {
        r.ok(
            matches!(studio(w).prompts.front(), Some(Prompt::KeepLive)),
            "Stop with a live edit asks Keep or Discard",
        );
        w.write_message(StudioCommand::Answer(Answer::Discard));
    });
    p.until("the game has ended", 30, |w| {
        !studio(w)
            .session()
            .is_some_and(|s| s.play().state().has_process())
    });
    p.act(30, "item 6: the Console of a plain Play", |w, r| {
        let s = studio(w);
        let play = s.session().unwrap().play();
        let bad: Vec<String> = play
            .console()
            .iter()
            .filter(|e| e.level >= prism_slp::Level::Warn)
            .map(|e| format!("{:?} {:?}: {}", e.level, e.source, e.message))
            .collect();
        r.ok(
            bad.is_empty(),
            format!("no Warn or Error from a plain Play ({bad:?})"),
        );
    });
    p.act(2, "close", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
}
