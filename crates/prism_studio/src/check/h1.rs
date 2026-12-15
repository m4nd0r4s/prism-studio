//! H1 (Hierarchy II and typed drag and drop) in the scripted check: the Create menu (groups, shapes,
//! lights, cameras, the project's prefabs), inline rename in the row (accept on blur, a change
//! that is none), the search tokens, the instance row's menu, Unpack, and what each target does
//! with a drag from Assets (a row, the empty area, the Scene view) and why it refuses the rest.

use super::*;
use crate::drag::Target;
use crate::scene_model::{Preset, SceneCmd};
use crate::scene_ui;
use bevy_prism::inspector::widgets::kit::MenuItem;

const H1: &str = "assets/h1.scene.ron";
const PED: &str = "assets/prefabs/h1_ped.prefab.ron";
const PED_ASSET: &str = "prefabs/h1_ped.prefab.ron";

const H1_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "H1",
    entities: [
        ( id: "box", name: "Box", components: { "PrimitiveMesh": ( shape: Cuboid(1.0, 1.0, 1.0), color: (0.5, 0.5, 0.5) ) } ),
        ( id: "icon", name: "Icon", components: { "Sprite": () } ),
        ( id: "ped", name: "Pedestal", of: "prefabs/h1_ped.prefab.ron" ),
    ],
)
"#;

const PED_TEXT: &str = r#"(
    version: 1,
    role: Prefab,
    name: "Ped",
    entities: [
        ( id: "base", name: "Base", components: { "PrimitiveMesh": ( shape: Cuboid(1.0, 0.4, 1.0), color: (0.5, 0.5, 0.6) ) } ),
        ( id: "crystal", name: "Crystal", parent: "base", components: { "PointLight": () } ),
    ],
)
"#;

#[derive(Resource)]
struct Memo(String);

fn count(w: &World, needle: &str) -> usize {
    scene_text(w).matches(needle).count()
}

fn names(w: &World) -> Vec<String> {
    studio(w)
        .scene
        .scene
        .as_ref()
        .map(|s| s.entities.iter().map(|e| e.name.clone()).collect())
        .unwrap_or_default()
}

fn row_names(w: &World) -> Vec<String> {
    let st = &studio(w).scene;
    st.rows
        .iter()
        .filter_map(|r| Some(st.scene.as_ref()?.entities.get(r.index)?.name.clone()))
        .collect()
}

fn menu_ids(items: &[MenuItem], out: &mut Vec<String>) {
    for i in items {
        if let MenuItem::Entry(e) = i {
            out.push(e.id.to_string());
            menu_ids(&e.submenu, out);
        }
    }
}

/// Drags the assets `paths` (as Assets starts a drag) and drops them on `target`: how many
/// commands the drop sends, or why it was refused.
fn drop_on(w: &mut World, paths: &[&str], target: &Target) -> Result<usize, String> {
    w.resource_mut::<Studio>().browser.drag = Some(paths.iter().map(|s| s.to_string()).collect());
    let plan = studio(w).drop_plan(target);
    w.resource_mut::<Studio>().browser.drag = None;
    let cmds = plan.expect("a drag is on")?;
    let n = cmds.len();
    for c in cmds {
        w.write_message(c);
    }
    Ok(n)
}

fn undo_h1(w: &mut World) -> bool {
    w.resource_mut::<Studio>()
        .into_inner()
        .session
        .as_mut()
        .expect("a project")
        .docs_mut()
        .get_mut(H1)
        .is_some_and(|d| d.undo())
}

pub fn run(p: &mut Prog, root: &Path) {
    let dir = root.to_path_buf();
    p.act(
        2,
        "H1: write the scene and its prefab, open the scene",
        move |w, _| {
            let _ = fs::create_dir_all(dir.join("assets/prefabs"));
            let _ = fs::write(dir.join(PED), PED_TEXT);
            let _ = fs::write(dir.join(H1), H1_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: H1.into(),
                line: None,
            });
        },
    );
    p.until("the H1 scene is on screen", 20, |w| {
        studio(w).scene.current.as_deref() == Some(H1)
            && studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| s.get("ped.crystal").is_some())
    });
    p.until("the library has loaded", 30, |w| {
        session(w).library_status() == prism_studio_core::session::LibraryStatus::Ready
    });
    p.until("the library knows the prefab", 40, |w| {
        studio(w)
            .session()
            .and_then(|s| s.with_library(|lib| lib.files().contains_key(PED_ASSET)))
            .unwrap_or(false)
    });

    // ---- the Create menu ----------------------------------------------------------------------
    p.act(
        2,
        "H1: the Create menu has the groups and the prefabs",
        |w, r| {
            let items = scene_ui::create_menu(w, "", true);
            let mut ids = Vec::new();
            menu_ids(&items, &mut ids);
            for want in [
                "empty",
                "cube",
                "capsule",
                "cone",
                "torus",
                "sun",
                "spot",
                "ambient",
                "camera",
                "camera2d",
                "prefab:prefabs/h1_ped.prefab.ron",
            ] {
                r.ok(
                    ids.iter().any(|i| i == want),
                    format!("the Create menu has `{want}`"),
                );
            }
            for preset in [
                Preset::Cone,
                Preset::Torus,
                Preset::SpotLight,
                Preset::Camera2d,
            ] {
                scmd(
                    w,
                    SceneCmd::Create {
                        preset,
                        parent: None,
                    },
                );
            }
        },
    );
    p.act(
        8,
        "H1: the new entities are in the file and spawn clean",
        |w, r| {
            let text = scene_text(w);
            for want in [
                "Cone(0.5, 1.0)",
                "Torus(0.25, 0.5)",
                "SpotLight",
                "Camera2d",
            ] {
                r.ok(text.contains(want), format!("the file has `{want}`"));
            }
            let probs = studio(w).scene.spawn.problems.clone();
            r.ok(probs.is_empty(), format!("no spawn problem ({probs:?})"));
        },
    );

    // ---- inline rename ------------------------------------------------------------------------
    // the last Create left "Camera 2D" in rename
    p.until("the row shows a text field", 10, |w| {
        scene_ui::rename_field(w).is_some()
    });
    p.act(2, "H1: type a name", |w, r| {
        let (field, focused) = scene_ui::rename_field(w).expect("the field");
        let held = w.resource::<bevy::input_focus::InputFocus>().get();
        r.ok(
            focused,
            format!("the field has the focus (focus is on {held:?}, field {field:?})"),
        );
        if !focused {
            w.resource_mut::<bevy::input_focus::InputFocus>()
                .set(field, bevy::input_focus::FocusCause::Navigated);
        }
        r.ok(
            studio(w).scene.renaming.is_some(),
            "a new entity starts in rename",
        );
        let (field, _) = scene_ui::rename_field(w).expect("the field");
        let mut t = w.get_mut::<EditableText>(field).expect("a text field");
        t.queue_edit(bevy::text::TextEdit::SelectAll);
        t.queue_edit(bevy::text::TextEdit::Insert("Hud".into()));
    });
    p.act(3, "H1: click away", |w, _| {
        w.resource_mut::<bevy::input_focus::InputFocus>().clear();
    });
    p.until("the name is written and the field gone", 10, |w| {
        names(w).contains(&"Hud".to_string()) && scene_ui::rename_field(w).is_none()
    });
    p.act(2, "H1: F2 on Box", |w, r| {
        let before = scene_text(w);
        scmd(w, SceneCmd::BeginRename("box".into()));
        r.ok(before == scene_text(w), "BeginRename writes nothing");
    });
    p.until("the field is back, with the focus", 10, |w| {
        scene_ui::rename_field(w).is_some_and(|(_, focused)| focused)
    });
    p.act(2, "H1: click away without typing", |w, _| {
        w.resource_mut::<bevy::input_focus::InputFocus>().clear();
    });
    p.until("the rename ended", 10, |w| {
        scene_ui::rename_field(w).is_none() && studio(w).scene.renaming.is_none()
    });
    p.act(
        1,
        "H1: still named Box, and the rename was one step",
        |w, r| {
            r.ok(
                names(w).contains(&"Box".to_string()),
                "the name is still Box",
            );
            let label = session(w)
                .docs()
                .get(H1)
                .and_then(|d| d.undo_label().map(str::to_string));
            r.ok(
                label.as_deref().is_some_and(|l| l.ends_with("/name")),
                format!("the last step is the rename ({label:?})"),
            );
        },
    );

    // ---- search tokens ------------------------------------------------------------------------
    p.act(2, "H1: tokens narrow the search", |w, _| {
        scmd(w, SceneCmd::Search("is:instance".into()));
    });
    p.act(3, "H1: is:instance lists the instance", |w, r| {
        r.ok(
            row_names(w) == ["Pedestal"],
            format!("is:instance → {:?}", row_names(w)),
        );
        scmd(w, SceneCmd::Search("has:spot".into()));
    });
    p.act(3, "H1: has:spot lists the spot", |w, r| {
        r.ok(
            row_names(w) == ["Spot"],
            format!("has:spot → {:?}", row_names(w)),
        );
        scmd(w, SceneCmd::Search("is:locked".into()));
    });
    p.act(
        3,
        "H1: is:locked lists nothing; clearing brings the tree back",
        |w, r| {
            r.ok(row_names(w).is_empty(), "nothing is locked");
            scmd(w, SceneCmd::Search(String::new()));
        },
    );

    // ---- the instance row's menu --------------------------------------------------------------
    p.act(
        4,
        "H1: the instance row has Open, Select prefab asset, Unpack",
        |w, r| {
            let ids = scene_ui::row_menu_ids(w, "ped");
            for want in [
                "open:prefabs/h1_ped.prefab.ron",
                "reveal:prefabs/h1_ped.prefab.ron",
                "unpack",
            ] {
                r.ok(
                    ids.iter().any(|i| i == want),
                    format!("the instance's menu has `{want}` ({ids:?})"),
                );
            }
            r.ok(
                !scene_ui::row_menu_ids(w, "box")
                    .iter()
                    .any(|i| i == "unpack"),
                "a plain entity has no Unpack",
            );
        },
    );

    // ---- drops from Assets --------------------------------------------------------------------
    p.act(
        2,
        "H1: a prefab dropped on a row is an instance under it",
        |w, r| {
            r.ok(
                count(w, "of: \"prefabs/h1_ped.prefab.ron\"") == 1,
                "one instance before",
            );
            let n = drop_on(w, &[PED_ASSET], &Target::Row("box".into()));
            r.ok(n == Ok(1), format!("the row takes a prefab ({n:?})"));
        },
    );
    p.act(6, "H1: …written with the row as its parent", |w, r| {
        r.ok(
            count(w, "of: \"prefabs/h1_ped.prefab.ron\"") == 2,
            "a second instance is in the file",
        );
        let s = studio(w).scene.source.clone().expect("scene");
        r.ok(
            s.entities
                .iter()
                .any(|e| e.instance.is_some() && e.parent.as_deref() == Some("box")),
            "its parent is the row it was dropped on",
        );
    });
    p.act(
        2,
        "H1: a material on a mesh row; on a sprite row it is refused",
        |w, r| {
            let n = drop_on(w, &["materials/rock.mat.ron"], &Target::Row("box".into()));
            r.ok(n.is_ok(), format!("a mesh takes a material ({n:?})"));
            let n = drop_on(w, &["materials/rock.mat.ron"], &Target::Row("icon".into()));
            r.ok(
                n.as_ref().is_err_and(|e| e.contains("mesh")),
                format!("a sprite refuses it, with the reason ({n:?})"),
            );
        },
    );
    p.act(6, "H1: …DynamicMaterial3d is on the box", |w, r| {
        let has = studio(w)
            .scene
            .source
            .as_ref()
            .and_then(|s| s.get("box"))
            .is_some_and(|e| e.component("DynamicMaterial3d").is_some());
        r.ok(has, "the box has its material");
    });
    p.act(
        2,
        "H1: a texture: root makes a Sprite, a mesh refuses, a Sprite takes it",
        |w, r| {
            let n = drop_on(w, &["textures/moss.png"], &Target::Root);
            r.ok(n == Ok(1), format!("the root takes a texture ({n:?})"));
            let n = drop_on(w, &["textures/moss.png"], &Target::Row("box".into()));
            r.ok(n.is_err(), "a mesh row refuses a texture");
            let n = drop_on(w, &["textures/moss.png"], &Target::Row("icon".into()));
            r.ok(n == Ok(1), "a Sprite row takes it as its image");
        },
    );
    p.act(
        6,
        "H1: …the Sprite entity and the image are in the file",
        |w, r| {
            r.ok(
                count(w, "textures/moss.png") == 2,
                "the new Sprite and the icon both name the texture",
            );
        },
    );
    p.act(
        2,
        "H1: a prefab dropped in the Scene view is placed",
        |w, _| {
            w.resource_mut::<Studio>().browser.drag = Some(vec![PED_ASSET.to_string()]);
            w.write_message(crate::viewport::ViewportInput::Drop {
                pos: Vec2::new(300.0, 220.0),
            });
        },
    );
    p.act(8, "H1: …a third instance", |w, r| {
        w.resource_mut::<Studio>().browser.drag = None;
        r.ok(
            count(w, "of: \"prefabs/h1_ped.prefab.ron\"") == 3,
            "the Scene view took the prefab",
        );
    });
    p.act(
        2,
        "H1: entities are refused by the Scene view; a field takes one asset",
        |w, r| {
            w.resource_mut::<Studio>().scene.drag = Some("box".into());
            let plan = studio(w).drop_plan(&Target::Viewport([1.0, 0.0, 1.0]));
            w.resource_mut::<Studio>().scene.drag = None;
            r.ok(
                plan.is_some_and(|p| p.is_err()),
                "the Scene view does not take entities",
            );
            w.resource_mut::<Studio>().browser.drag = Some(vec!["textures/moss.png".into()]);
            let image = studio(w).field_drop("Image");
            let audio = studio(w).field_drop("AudioSource");
            w.resource_mut::<Studio>().browser.drag = None;
            r.ok(
                image == Some(Ok("textures/moss.png".into())),
                "an Image field takes the texture",
            );
            r.ok(
                audio.is_some_and(|a| a.is_err()),
                "an audio field refuses it",
            );
        },
    );

    // ---- Unpack -------------------------------------------------------------------------------
    p.act(2, "H1: Unpack turns the instance into entities", |w, r| {
        r.ok(
            studio(w)
                .scene
                .source
                .as_ref()
                .and_then(|s| s.get("ped"))
                .is_some_and(|e| e.instance.is_some()),
            "ped is an instance",
        );
        let before = scene_text(w);
        w.insert_resource(Memo(before));
        scmd(w, SceneCmd::Unpack("ped".into()));
    });
    p.act(
        6,
        "H1: …plain entities with the dotted ids, one undo step",
        |w, r| {
            let src = studio(w).scene.source.clone().expect("scene");
            r.ok(
                src.get("ped").is_some_and(|e| e.instance.is_none())
                    && src
                        .get("ped.crystal")
                        .and_then(|e| e.component("PointLight"))
                        .is_some(),
                "ped.crystal is its own entity with its component",
            );
            let label = session(w)
                .docs()
                .get(H1)
                .and_then(|d| d.undo_label().map(str::to_string));
            r.ok(
                label.as_deref().is_some_and(|l| l.starts_with("Unpack")),
                format!("one step, {label:?}"),
            );
            let undone = undo_h1(w);
            r.ok(
                undone && scene_text(w) == w.resource::<Memo>().0,
                "one undo puts the instance back, byte for byte",
            );
        },
    );
    p.act(2, "H1: save, so the project closes clean", |w, _| {
        w.write_message(StudioCommand::Save);
    });
    p.act(4, "H1 done", |_, _| {});
}
