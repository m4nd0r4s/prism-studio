//! The prefab asset type (F2) in the scripted check: New Prefab from the browser, Make prefab from
//! selection, Prefab mode (the pill and the neutral key light, gone again in a scene), a prefab
//! dropped on the Scene view is an instance, a scene dropped on it opens, and "Used by".

use super::*;
use crate::browser::{AssetCmd, NewKind};
use crate::drag::Target;
use crate::scene_model::SceneCmd;

const LEVEL: &str = "assets/pf_level.scene.ron";
const LEVEL_ASSET: &str = "pf_level.scene.ron";
const BASE: &str = "assets/prefabs/pf_base.prefab.ron";
const BASE_ASSET: &str = "prefabs/pf_base.prefab.ron";

const LEVEL_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "PF",
    entities: [
        ( id: "post", name: "Post", components: { "Transform": ( translation: (2.0, 0.0, 0.0) ), "PrimitiveMesh": ( shape: Cuboid(0.4, 2.0, 0.4), color: (0.6, 0.5, 0.4) ) } ),
        ( id: "lamp", name: "Lamp", parent: "post", components: { "Transform": ( translation: (0.0, 1.2, 0.0) ), "PointLight": () } ),
        ( id: "box", name: "Box", components: { "PrimitiveMesh": ( shape: Cuboid(1.0, 1.0, 1.0), color: (0.5, 0.5, 0.5) ) } ),
    ],
)
"#;

const BASE_TEXT: &str = r#"(
    version: 1,
    role: Prefab,
    name: "Base",
    entities: [
        ( id: "root", name: "Base", components: { "Transform": (), "PrimitiveMesh": ( shape: Cuboid(1.0, 0.4, 1.0), color: (0.5, 0.5, 0.6) ) } ),
    ],
)
"#;

#[derive(Resource)]
struct Memo(usize);

/// The Prefab-mode pill is on screen (built always, shown in Prefab mode).
fn pill(w: &mut World) -> bool {
    let mut q = w.query::<(&Name, &Node)>();
    q.iter(w).any(|(n, node)| {
        n.as_str() == "studio.viewport.prefab_mode" && node.display != Display::None
    })
}

fn a(w: &mut World, c: AssetCmd) {
    w.write_message(StudioCommand::Assets(c));
}

fn files(w: &World) -> Vec<String> {
    studio(w)
        .session()
        .and_then(|s| s.with_library(|l| l.files().keys().cloned().collect()))
        .unwrap_or_default()
}

fn kind_of(w: &World, path: &str) -> Option<String> {
    studio(w)
        .session()
        .and_then(|s| s.with_library(|l| l.get(path).map(|e| e.kind.as_str().to_string())))
        .flatten()
}

fn used_by(w: &World, path: &str) -> usize {
    studio(w)
        .session()
        .and_then(|s| s.with_library(|l| l.used_by(path).len()))
        .unwrap_or(0)
}

fn open(w: &mut World, rel: &str) {
    w.write_message(StudioCommand::OpenDocument {
        rel: rel.into(),
        line: None,
    });
}

/// What dropping `path` on `target` plans (the drag is on for the call only).
fn plan(w: &mut World, path: &str, target: &Target) -> Result<Vec<StudioCommand>, String> {
    w.resource_mut::<Studio>().browser.drag = Some(vec![path.to_string()]);
    let plan = studio(w).drop_plan(target);
    w.resource_mut::<Studio>().browser.drag = None;
    plan.expect("a drag is on")
}

pub fn run(p: &mut Prog, root: &Path) {
    let dir = root.to_path_buf();
    p.act(
        2,
        "PF: write a level and a prefab, open the level",
        move |w, _| {
            let _ = fs::create_dir_all(dir.join("assets/prefabs"));
            let _ = fs::write(dir.join(LEVEL), LEVEL_TEXT);
            let _ = fs::write(dir.join(BASE), BASE_TEXT);
            open(w, LEVEL);
        },
    );
    p.until("the PF level is on screen", 30, |w| {
        studio(w).scene.current.as_deref() == Some(LEVEL)
            && studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| s.get("lamp").is_some())
    });
    p.until("the library knows the prefab", 40, |w| {
        files(w).iter().any(|f| f == BASE_ASSET)
    });

    // ---- the kind -----------------------------------------------------------------------------
    p.act(
        2,
        "PF: a .prefab.ron is a Prefab, a .scene.ron a Scene",
        |w, r| {
            r.ok(
                kind_of(w, BASE_ASSET).as_deref() == Some("Prefab"),
                format!("the prefab's kind is Prefab ({:?})", kind_of(w, BASE_ASSET)),
            );
            r.ok(
                kind_of(w, LEVEL_ASSET).as_deref() == Some("Scene"),
                "the level's kind is Scene",
            );
        },
    );

    // ---- New Prefab from the browser ----------------------------------------------------------
    p.act(2, "PF: New Prefab names it and writes it", |w, _| {
        a(w, AssetCmd::NewTyped(NewKind::Prefab));
        a(w, AssetCmd::EntryText("pfnew".into()));
        a(w, AssetCmd::EntrySubmit);
    });
    p.until("the new prefab is in the library", 40, |w| {
        files(w).iter().any(|f| f.ends_with("pfnew.prefab.ron"))
    });
    p.act(2, "PF: …one root entity, role Prefab", |w, r| {
        let rel = files(w)
            .into_iter()
            .find(|f| f.ends_with("pfnew.prefab.ron"))
            .unwrap_or_default();
        let path = studio(w)
            .session()
            .map(|s| s.project().root().join("assets").join(&rel));
        let text = path
            .and_then(|p| fs::read_to_string(p).ok())
            .unwrap_or_default();
        r.ok(text.contains("role: Prefab"), "the role is Prefab");
        r.ok(
            text.matches("id: \"").count() == 1,
            "it has exactly one entity",
        );
    });

    // ---- Make prefab from selection -----------------------------------------------------------
    p.act(2, "PF: select the Post (with its Lamp)", |w, _| {
        w.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: "post".into(),
            extend: false,
            range: false,
        }));
    });
    p.act(2, "PF: Make prefab from selection", |w, _| {
        w.write_message(StudioCommand::Scene(SceneCmd::MakePrefab));
    });
    p.until("prefabs/post.prefab.ron exists", 40, |w| {
        files(w).iter().any(|f| f == "prefabs/post.prefab.ron")
    });
    p.act(
        4,
        "PF: …the level holds an instance of it, the Lamp went with it",
        |w, r| {
            r.ok(
                scene_text(w).contains("of: \"prefabs/post.prefab.ron\""),
                "the level has an instance of the new prefab",
            );
            let s = studio(w).scene.source.clone().expect("scene");
            r.ok(
                s.entities.iter().all(|e| e.id != "lamp"),
                "the Lamp is not a loose entity of the level any more",
            );
            // "Used by" reads the files: save the level first
            w.write_message(StudioCommand::Save);
        },
    );
    p.until("Used by: the level names the new prefab once", 60, |w| {
        used_by(w, "prefabs/post.prefab.ron") == 1
    });

    // ---- drag and drop ------------------------------------------------------------------------
    p.act(
        2,
        "PF: a prefab dropped on the Scene view is an instance",
        |w, r| {
            let before = scene_text(w).matches("of: \"").count();
            let cmds = plan(w, BASE_ASSET, &Target::Viewport([1.0, 0.0, 1.0]));
            r.ok(
                cmds.is_ok(),
                format!("the Scene view takes a prefab ({cmds:?})"),
            );
            for c in cmds.unwrap_or_default() {
                w.write_message(c);
            }
            w.insert_resource(Memo(before));
        },
    );
    p.act(6, "PF: …it is in the file", |w, r| {
        let before = w.resource::<Memo>().0;
        r.ok(
            scene_text(w).matches("of: \"").count() == before + 1,
            "one more instance in the level",
        );
        w.write_message(StudioCommand::Save);
    });
    p.until("Used by: the base prefab is named once", 60, |w| {
        used_by(w, BASE_ASSET) == 1
    });
    p.act(2, "PF: a scene dropped opens (not an instance)", |w, r| {
        let cmds = plan(w, LEVEL_ASSET, &Target::Viewport([0.0, 0.0, 0.0])).unwrap_or_default();
        r.ok(
            cmds.len() == 1 && matches!(cmds[0], StudioCommand::Assets(AssetCmd::Open(_))),
            format!("a scene opens ({cmds:?})"),
        );
    });

    // ---- Prefab mode --------------------------------------------------------------------------
    p.act(2, "PF: open the prefab", |w, r| {
        r.ok(!pill(w), "no Prefab-mode pill in a level");
        r.ok(
            crate::viewport::prefab_light_count(w) == 0,
            "no neutral light in a level",
        );
        open(w, "assets/prefabs/post.prefab.ron");
    });
    p.until("the prefab is the current scene", 120, |w| {
        studio(w).scene.current.as_deref() == Some("assets/prefabs/post.prefab.ron")
    });
    p.act(4, "PF: the viewport shows it", |w, r| {
        r.ok(
            studio(w).view.mode == crate::model::ViewMode::Viewport,
            format!("the view mode is the viewport ({:?})", studio(w).view.mode),
        );
        r.ok(
            crate::viewport::prefab_mode(studio(w)),
            "Prefab mode is on for a .prefab.ron",
        );
    });
    p.until("Prefab mode: the pill is up", 120, pill);
    p.act(6, "PF: …alone, with the neutral light", |w, r| {
        r.ok(
            crate::viewport::prefab_light_count(w) == 1,
            "one neutral key light",
        );
        r.ok(
            studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| !s.entities.is_empty() && s.get("box").is_none()),
            "only the prefab's entities, none of the level",
        );
    });
    p.act(2, "PF: back to the level", |w, _| open(w, LEVEL));
    p.until("the level is back, the pill is gone", 40, |w| {
        studio(w).scene.current.as_deref() == Some(LEVEL) && !pill(w)
    });
    p.act(4, "PF: …and the neutral light with it", |w, r| {
        r.ok(
            crate::viewport::prefab_light_count(w) == 0,
            "no neutral light in a level again",
        );
    });
}
