//! D1 (Details II) in the scripted check: the Enabled switch (Bevy's `Disabled` on the subtree),
//! multi-edit with mixed values, the component menu and the clipboard.

use super::*;
use crate::details_ui;
use crate::scene_model::SceneCmd;
use prism_scene::Value;

const D1: &str = "assets/d1.scene.ron";

const D1_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "D1",
    entities: [
        ( id: "lamp_a", name: "Lamp A", components: { "PointLight": ( intensity: 1200.0 ), "Transform": ( translation: (0.0, 1.0, 0.0) ) } ),
        ( id: "lamp_b", name: "Lamp B", components: { "PointLight": ( intensity: 1500.0 ), "Transform": ( translation: (2.0, 1.0, 0.0) ) } ),
        ( id: "lamp_c", name: "Lamp C", components: { "PointLight": ( intensity: 1234.0 ), "Transform": ( translation: (4.0, 1.0, 0.0) ) } ),
        ( id: "grp", name: "Group" ),
        ( id: "kid", name: "Kid", parent: "grp", components: { "PrimitiveMesh": ( shape: Cuboid(1.0, 1.0, 1.0), color: (1.0, 0.0, 0.0) ), "volley::Ship": ( speed: 7.5, icon: "textures/ship.png" ) } ),
    ],
)
"#;

fn sel(w: &mut World, id: &str, extend: bool) {
    scmd(
        w,
        SceneCmd::Select {
            id: id.into(),
            extend,
            range: false,
        },
    );
}

fn intensity(w: &World, id: &str) -> Option<f64> {
    studio(w)
        .scene
        .scene
        .as_ref()?
        .get(id)?
        .component("PointLight")?
        .value
        .field("intensity")?
        .as_f64()
}

fn has_light(w: &World, id: &str) -> bool {
    studio(w)
        .scene
        .scene
        .as_ref()
        .and_then(|s| s.get(id))
        .is_some_and(|e| e.component("PointLight").is_some())
}

/// The ids of the spawned entities that carry `Disabled` (a default query skips them).
fn disabled(w: &mut World) -> Vec<String> {
    use bevy::ecs::entity_disabling::Disabled;
    let mut q =
        w.query_filtered::<&prism_scene::spawn::SceneEntityId, (With<Disabled>, Allow<Disabled>)>();
    let mut v: Vec<String> = q.iter(w).map(|i| i.0.clone()).collect();
    v.sort();
    v
}

fn undo_label(w: &World) -> Option<String> {
    session(w)
        .docs()
        .get(D1)
        .and_then(|d| d.undo_label().map(str::to_string))
}

fn docs_mut(w: &mut World) -> &mut prism_studio_core::document::Documents {
    w.resource_mut::<Studio>()
        .into_inner()
        .session
        .as_mut()
        .expect("a project")
        .docs_mut()
}

fn n_enabled(w: &mut World) -> usize {
    w.query::<&details_ui::SceneField>()
        .iter(w)
        .filter(|f| matches!(f.kind, details_ui::FieldKind::Enabled))
        .count()
}

fn n_menu(w: &mut World, kind: details_ui::MenuButton, comp: Option<&str>) -> usize {
    let mut q = w.query::<(&details_ui::MenuButton, &details_ui::ApplyScope)>();
    q.iter(w)
        .filter(|(k, s)| **k == kind && comp.is_none_or(|c| s.0.as_deref() == Some(c)))
        .count()
}

pub fn run(p: &mut Prog, root: &Path) {
    let dir = root.to_path_buf();
    p.act(2, "D1: write and open the scene", move |w, _| {
        let _ = fs::write(dir.join(D1), D1_TEXT);
        w.insert_resource(crate::clip::ClipMirror {
            text: String::new(),
            system: false,
        });
        w.write_message(StudioCommand::OpenDocument {
            rel: D1.into(),
            line: None,
        });
    });
    p.until("the D1 scene is on screen", 120, |w| {
        studio(w).scene.current.as_deref() == Some(D1)
            && studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| s.get("lamp_a").is_some())
    });

    p.act(1, "Details in the zone", |w, _| {
        w.write_message(InspectorUiCommand::Show(pages::DETAILS));
        w.resource_mut::<crate::dock::DockState>().focused = None;
    });
    p.until("the Details page", 10, |w| page_ready(w, pages::DETAILS));

    // ---- Enabled ------------------------------------------------------------------------------
    p.act(2, "D1: disable a group from its header", |w, _| {
        sel(w, "grp", false);
    });
    p.act(
        4,
        "the header has the switch and the badge-less entity menu",
        |w, r| {
            let v = details_ui::view(w).expect("Details has an entity");
            r.ok(v.enabled, "an entity starts enabled");
            r.ok(n_enabled(w) == 1, "Details has one Enabled switch");
            r.ok(
                n_menu(w, details_ui::MenuButton::Entity, None) == 1,
                "and the entity menu",
            );
            scmd(
                w,
                SceneCmd::SetEnabled {
                    ids: vec!["grp".into()],
                    enabled: false,
                },
            );
        },
    );
    p.act(6, "Disabled lands on the group and its subtree", |w, r| {
        let off = disabled(w);
        r.ok(
            off == ["grp", "kid"],
            format!("the group and its child are disabled in the world ({off:?})"),
        );
        r.ok(
            scene_text(w).contains("\"Disabled\""),
            "the file has one Disabled component",
        );
        r.ok(
            undo_label(w).as_deref() == Some("Disable Group"),
            format!("one undo step, Disable Group ({:?})", undo_label(w)),
        );
        let v = details_ui::view(w).expect("Details");
        r.ok(
            !v.enabled && v.comps.iter().all(|c| c.short != "Disabled"),
            "Details shows it as the switch, not as a section",
        );
        scmd(
            w,
            SceneCmd::SetEnabled {
                ids: vec!["grp".into()],
                enabled: true,
            },
        );
    });
    p.act(6, "enable again", |w, r| {
        r.ok(disabled(w).is_empty(), "nothing is disabled any more");
        r.ok(
            !scene_text(w).contains("Disabled"),
            "the component is gone from the file",
        );
    });

    // ---- multi-edit and mixed values ----------------------------------------------------------
    p.act(2, "D1: select three lamps", |w, _| {
        sel(w, "lamp_a", false);
        sel(w, "lamp_b", true);
        sel(w, "lamp_c", true);
    });
    p.act(
        6,
        "Details shows the intersection with mixed marks",
        |w, r| {
            let v = details_ui::view(w).expect("Details");
            r.ok(v.selected == 3, "three entities are selected");
            let pl = v.comps.iter().find(|c| c.short == "PointLight");
            r.ok(
                pl.is_some_and(|c| c.others.len() == 2),
                "the PointLight section carries the other two lamps",
            );
            r.ok(
                v.comps.iter().any(|c| c.short == "Transform"),
                "Transform is common to the three",
            );
            let m = w.query::<&details_ui::MixedMark>().iter(w).count();
            r.ok(
                m >= 1,
                format!("a field that differs shows the dash ({m} mixed rows)"),
            );
            scmd(
                w,
                SceneCmd::SetFieldMany {
                    ty: "PointLight".into(),
                    path: vec!["intensity".into()],
                    edits: ["lamp_a", "lamp_b", "lamp_c"]
                        .iter()
                        .map(|i| (i.to_string(), Value::Float(2000.0)))
                        .collect(),
                    gesture: None,
                    label: "Set intensity on 3 entities".into(),
                },
            );
        },
    );
    p.act(6, "one step sets all three", |w, r| {
        r.ok(
            ["lamp_a", "lamp_b", "lamp_c"]
                .iter()
                .all(|i| intensity(w, i) == Some(2000.0)),
            "typing a value sets it on all three",
        );
        r.ok(
            undo_label(w).as_deref() == Some("Set intensity on 3 entities"),
            format!("one undo step ({:?})", undo_label(w)),
        );
        let doc = docs_mut(w).get_mut(D1).expect("doc");
        doc.undo();
    });
    p.act(4, "and one undo gives every value back", |w, r| {
        r.ok(
            intensity(w, "lamp_a") == Some(1200.0)
                && intensity(w, "lamp_b") == Some(1500.0)
                && intensity(w, "lamp_c") == Some(1234.0),
            "one undo gives every value back",
        );
    });
    p.act(4, "a scrub on three keeps their differences", |w, _| {
        for (step, is_final) in [(1250.0, false), (1300.0, true)] {
            scmd(
                w,
                SceneCmd::SetFieldMany {
                    ty: "PointLight".into(),
                    path: vec!["intensity".into()],
                    edits: [("lamp_a", 1200.0), ("lamp_b", 1500.0), ("lamp_c", 1234.0)]
                        .iter()
                        .map(|(i, base)| (i.to_string(), Value::Float(base + (step - 1200.0))))
                        .collect(),
                    gesture: Some(is_final),
                    label: "Set intensity on 3 entities".into(),
                },
            );
        }
    });
    p.act(
        6,
        "the drag was one step and kept the differences",
        |w, r| {
            r.ok(
                intensity(w, "lamp_a") == Some(1300.0)
                    && intensity(w, "lamp_b") == Some(1600.0)
                    && intensity(w, "lamp_c") == Some(1334.0),
                "each lamp moved by the same amount",
            );
            r.ok(
                undo_label(w).as_deref() == Some("Set intensity on 3 entities"),
                "named for the three",
            );
            let doc = docs_mut(w).get_mut(D1).expect("doc");
            doc.undo();
        },
    );
    p.act(4, "the undo took the whole drag", |w, r| {
        r.ok(
            intensity(w, "lamp_a") == Some(1200.0) && intensity(w, "lamp_c") == Some(1234.0),
            "a single undo takes the whole drag back",
        );
    });

    // ---- the component menu and the clipboard ---------------------------------------------------
    p.act(2, "D1: copy a component, paste its values", |w, _| {
        sel(w, "lamp_a", false);
        scmd(
            w,
            SceneCmd::SetField {
                id: "lamp_a".into(),
                ty: "PointLight".into(),
                path: vec!["intensity".into()],
                value: Value::Float(777.0),
                gesture: None,
            },
        );
    });
    p.act(4, "the menu lists the commands", |w, r| {
        let items = details_ui::component_menu(w, "PointLight");
        r.ok(
            items.len() >= 5,
            format!(
                "Reset, Copy, Paste, Remove and separators ({})",
                items.len()
            ),
        );
        r.ok(
            n_menu(w, details_ui::MenuButton::Component, Some("PointLight")) == 1,
            "the section has a menu button",
        );
        details_ui::component_choice(w, "PointLight", "copy");
        let clip = crate::clip::read(w);
        r.ok(
            clip.starts_with("prism:component PointLight\n") && clip.contains("777"),
            "Copy puts `prism:component Type` and the values on the clipboard",
        );
        sel(w, "lamp_b", false);
    });
    p.act(4, "paste values onto another lamp", |w, _| {
        details_ui::component_choice(w, "PointLight", "paste");
    });
    p.act(6, "the values arrived", |w, r| {
        r.ok(
            intensity(w, "lamp_b") == Some(777.0),
            format!("Paste component values: {:?}", intensity(w, "lamp_b")),
        );
        r.ok(
            undo_label(w).as_deref() == Some("Paste PointLight values"),
            format!("one step ({:?})", undo_label(w)),
        );
        // a wrong type is refused and writes nothing
        crate::clip::write(w, "prism:component Camera3d\n()");
        details_ui::component_choice(w, "PointLight", "paste");
    });
    p.act(4, "a paste of another type is refused", |w, r| {
        r.ok(
            intensity(w, "lamp_b") == Some(777.0)
                && undo_label(w).as_deref() == Some("Paste PointLight values"),
            "the document did not change",
        );
        details_ui::component_choice(w, "PointLight", "reset");
    });
    p.act(6, "Reset gives the type's default", |w, r| {
        r.ok(
            undo_label(w).as_deref() == Some("Reset PointLight"),
            format!("one step, Reset PointLight ({:?})", undo_label(w)),
        );
        r.ok(
            intensity(w, "lamp_b") != Some(777.0),
            "the value is the type's again",
        );
        sel(w, "lamp_a", false);
        sel(w, "lamp_c", true);
    });
    p.act(4, "remove it from both", |w, _| {
        details_ui::component_choice(w, "PointLight", "remove");
    });
    p.act(
        6,
        "Remove component works on the whole selection",
        |w, r| {
            r.ok(
                !has_light(w, "lamp_a") && !has_light(w, "lamp_c") && has_light(w, "lamp_b"),
                "removed from the two selected, kept on the third",
            );
            r.ok(
                undo_label(w).as_deref() == Some("Remove PointLight from 2 entities"),
                format!("one step ({:?})", undo_label(w)),
            );
        },
    );
    // ---- the Add picker ---------------------------------------------------------------------------
    p.act(
        4,
        "the picker groups by category and knows the game's types",
        |w, r| {
            let es = details_ui::picker_entries(w);
            let cat = |name: &str| {
                es.iter()
                    .find(|e| e.short == name)
                    .map(|e| e.category.clone())
            };
            r.ok(
                cat("PointLight").as_deref() == Some("Lighting"),
                format!("PointLight is in Lighting ({:?})", cat("PointLight")),
            );
            r.ok(
                cat("Transform").as_deref() == Some("Transform"),
                format!("Transform is in Transform ({:?})", cat("Transform")),
            );
            r.ok(
                cat("Ship").as_deref() == Some("Game (volley)"),
                format!(
                    "the game's Ship, kept as written in the scene, is a Game type ({:?})",
                    cat("Ship")
                ),
            );
            let menu = details_ui::add_menu(w);
            r.ok(
                menu.len() > 20,
                format!("the menu lists the registry ({})", menu.len()),
            );
            sel(w, "lamp_a", false);
            sel(w, "lamp_c", true);
        },
    );
    p.act(4, "Add to both lamps, as one step", |w, _| {
        let path = details_ui::picker_entries(w)
            .into_iter()
            .find(|e| e.short == "PointLight")
            .expect("PointLight")
            .path;
        let (ty, value) = details_ui::add_choice(w, &path).expect("an entry");
        details_ui::remember_add(w, &ty);
        let ids = studio(w).scene.selection.clone();
        scmd(w, SceneCmd::AddComponentTo { ids, ty, value });
    });
    p.act(
        6,
        "both lamps have it, and it is the first of the recent",
        |w, r| {
            r.ok(
                has_light(w, "lamp_a") && has_light(w, "lamp_c"),
                "the component was added to both selected entities",
            );
            r.ok(
                undo_label(w).as_deref() == Some("Add PointLight to 2 entities"),
                format!("one step ({:?})", undo_label(w)),
            );
            let first = details_ui::add_menu(w).into_iter().find_map(|i| match i {
                bevy_prism::inspector::widgets::kit::menu::MenuItem::Entry(e) => Some(e),
                _ => None,
            });
            r.ok(
                first.is_some_and(|e| e.label.starts_with("PointLight") && e.enabled == false),
                "the recent one is first, and dimmed because lamp_c has it",
            );
        },
    );
    // ---- the asset field -----------------------------------------------------------------------------
    p.act(
        2,
        "D1: select the kid, whose game type names a texture",
        |w, _| {
            sel(w, "kid", false);
        },
    );
    p.act(
        6,
        "the handle is an asset field with a picker, a clear button and a drop target",
        |w, r| {
            let picks = w.query::<&details_ui::AssetPick>().iter(w).count();
            let drops = w.query::<&details_ui::AssetDrop>().iter(w).count();
            let clears = w.query::<&details_ui::AssetClear>().iter(w).count();
            r.ok(
                picks == 1 && drops == 1 && clears == 1,
                format!("one asset field ({picks} picker, {drops} drop target, {clears} clear)"),
            );
            let menu = details_ui::asset_menu(w, "Image");
            r.ok(!menu.is_empty(), "the picker always offers None");
            let field = w
                .query::<(Entity, &details_ui::SceneField)>()
                .iter(w)
                .find(|(_, f)| matches!(f.kind, details_ui::FieldKind::Asset))
                .map(|(e, _)| e)
                .expect("the asset text field");
            details_ui::set_asset(w, field, "textures/other.png");
        },
    );
    p.act(
        6,
        "a choice writes the path, the clear button empties it",
        |w, r| {
            r.ok(
                scene_text(w).contains("textures/other.png"),
                "the picked path is in the file",
            );
            r.ok(
                undo_label(w).is_some_and(|l| l.starts_with("Set ")),
                format!("as one undo step ({:?})", undo_label(w)),
            );
            let field = w
                .query::<(Entity, &details_ui::SceneField)>()
                .iter(w)
                .find(|(_, f)| matches!(f.kind, details_ui::FieldKind::Asset))
                .map(|(e, _)| e)
                .expect("the asset text field");
            details_ui::set_asset(w, field, "");
        },
    );
    p.act(6, "cleared", |w, r| {
        r.ok(
            !scene_text(w).contains("other.png"),
            "Clear took the path out of the file",
        );
    });
    // ---- asset Details ----------------------------------------------------------------------------
    p.until("the asset library is ready", 200, |w| {
        studio(w).session().is_some_and(|s| {
            s.with_library(|l| l.get("materials/rock.mat.ron").is_some())
                .unwrap_or(false)
        })
    });
    p.act(2, "D1: select a material in Assets", |w, _| {
        w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::Click {
            path: "materials/rock.mat.ron".into(),
            extend: false,
            range: false,
        }));
    });
    p.act(8, "Details shows the asset, by kind", |w, r| {
        r.ok(
            studio(w).browser.focus,
            "the last selection was the browser's, so Details follows it",
        );
        let texts: Vec<String> = w.query::<&Text>().iter(w).map(|t| t.0.clone()).collect();
        r.ok(
            texts.iter().any(|t| t == "params.moss_amount"),
            "a material shows its parameters",
        );
        r.ok(texts.iter().any(|t| t == "Size"), "with its size");
        sel(w, "grp", false);
    });
    p.act(6, "an entity selection takes Details back", |w, r| {
        r.ok(!studio(w).browser.focus, "the entity is the last selection");
        let texts: Vec<String> = w.query::<&Text>().iter(w).map(|t| t.0.clone()).collect();
        r.ok(
            !texts.iter().any(|t| t == "params.moss_amount"),
            "the material's body is gone",
        );
    });
    p.act(2, "D1: save, so the project closes clean", |w, _| {
        w.write_message(StudioCommand::Save);
    });
    p.act(4, "D1 done", |_, _| {});
}
