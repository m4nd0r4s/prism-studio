//! The scripted check of instances (session S8), with the **Milestone 0.2 gate scenario**: a
//! pedestal prefab, a red variant, three instances with overrides, **Apply to prefab**, the undo of
//! the group, and a clean diff.
//!
//! The real binary, the real window and viewport, driven by the same commands the Hierarchy and
//! Details send: instances show in the Hierarchy and the viewport with their prefab's entities;
//! Details tags each field *Inherited*, *Overridden* or *Default*; an override is one line of the
//! file; Apply moves a line into the prefab as one group across two files (an undo from either
//! file takes both back); the diff after saving is the lines meant; editing the prefab updates
//! every instance; a prefab that loses what an override addresses leaves an orphan, kept and
//! reported; a sealed field refuses the override; a prefab cannot contain itself; a variant opened
//! by itself takes overrides in its own patch; a field of a material that is per-instance is free,
//! the others offer **Make unique**.

use prism_doc::diff_lines;
use prism_scene::resolve::{ProblemKind, Source, below_top, source_of};
use prism_scene::{Address, Value};
use prism_studio_core::document::CloseMode;
use prism_studio_core::instance::{Revert, Scope};

use super::viewport::{entity, rt, view_shot};
use super::*;
use crate::details_ui;
use crate::scene_model::SceneCmd;

const PREFAB: &str = "assets/prefabs/crystal_pedestal.prefab.ron";
const RED: &str = "assets/prefabs/crystal_pedestal_red.prefab.ron";
const HALL: &str = "assets/hall.scene.ron";
const PREFAB_ASSET: &str = "prefabs/crystal_pedestal.prefab.ron";
const RED_ASSET: &str = "prefabs/crystal_pedestal_red.prefab.ron";
const GLASS: &str = "assets/glassroom.scene.ron";
const GLASS_PREFAB_REL: &str = "assets/prefabs/glass.prefab.ron";

const PREFAB_TEXT: &str = r#"// The pedestal prefab of the Studio 0.2 gate.
(
    version: 1,
    role: Prefab,
    name: "Crystal Pedestal",
    expose: [
        ( name: "tint", ty: Color, doc: "The crystal's colour", binds: ["crystal:PrimitiveMesh.color"] ),
    ],
    sealed: [ "base:PrimitiveMesh" ],
    entities: [
        ( id: "base", name: "Base",
          components: { "PrimitiveMesh": ( shape: Cuboid(1.2, 0.4, 1.2), color: (0.55, 0.55, 0.6) ), "Transform": ( translation: (0.0, 0.2, 0.0) ) } ),
        ( id: "crystal", name: "Crystal", parent: "base",
          components: { "PrimitiveMesh": ( shape: Sphere(0.35), color: (0.9, 0.9, 0.95) ), "Transform": ( translation: (0.0, 0.7, 0.0) ) } ),
        ( id: "lamp", name: "Lamp", parent: "crystal",
          components: { "PointLight": ( intensity: 4000.0, range: 6.0 ) } ),
    ],
)
"#;

const RED_TEXT: &str = r#"// A variant is a base and a patch.
(
    version: 1,
    role: Variant,
    name: "Crystal Pedestal (red)",
    base: "prefabs/crystal_pedestal.prefab.ron",
    overrides: {
        "$tint": (0.9, 0.2, 0.25),
    },
)
"#;

const HALL_TEXT: &str = r#"// The hall: three instances.
(
    version: 1,
    role: Level,
    name: "Hall",
    entities: [
        ( id: "sun", name: "Sun",
          components: { "DirectionalLight": ( shadow_maps_enabled: true ), "Transform": ( translation: (3.0, 6.0, 4.0), rotation: Euler(-0.9, 0.5, 0.0) ) } ),
        ( id: "ground", name: "Ground",
          components: { "PrimitiveMesh": ( shape: Plane(14.0), color: (0.45, 0.47, 0.5) ) } ),
        ( id: "pedestal_a", name: "Pedestal A", of: "prefabs/crystal_pedestal_red.prefab.ron",
          at: ( translation: (-2.0, 0.0, 0.0) ) ),
        ( id: "pedestal_b", name: "Pedestal B", of: "prefabs/crystal_pedestal_red.prefab.ron",
          at: ( translation: (0.0, 0.0, 0.0) ) ),
        ( id: "pedestal_c", name: "Pedestal C", of: "prefabs/crystal_pedestal.prefab.ron",
          at: ( translation: (2.0, 0.0, 0.0) ) ),
    ],
)
"#;

const GLASS_PREFAB: &str = "(\n    version: 1,\n    role: Prefab,\n    name: \"Glass\",\n    entities: [\n        ( id: \"pane\", name: \"Pane\", components: { \"Material\": \"materials/glass.mat.ron\" } ),\n    ],\n)\n";
const GLASS_MAT: &str = "( shader: \"materials/glass.wesl\", params: ( roughness: 0.2 ), instances: ( wetness: 0.0 ) )\n";
const GLASS_TEXT: &str = "(\n    version: 1,\n    role: Level,\n    name: \"Glassroom\",\n    entities: [\n        ( id: \"g\", name: \"G\", of: \"prefabs/glass.prefab.ron\" ),\n    ],\n)\n";

fn f(p: &str) -> Vec<String> {
    vec![p.to_string()]
}

fn st(w: &World) -> &crate::scene_model::SceneState {
    &studio(w).scene
}

fn value_of(w: &World, id: &str, ty: &str, field: &str) -> Option<Value> {
    st(w)
        .scene
        .as_ref()?
        .get(id)?
        .component(ty)?
        .value
        .field(field)
        .cloned()
}

fn float(w: &World, id: &str, ty: &str, field: &str) -> Option<f64> {
    value_of(w, id, ty, field)?.as_f64()
}

/// The colour of a crystal as the file writes it.
fn color_of(w: &World, id: &str) -> Option<String> {
    value_of(w, id, "PrimitiveMesh", "color").map(|v| v.to_ron())
}

fn select(w: &mut World, id: &str) {
    scmd(
        w,
        SceneCmd::Select {
            id: id.into(),
            extend: false,
            range: false,
        },
    );
}

fn set(w: &mut World, id: &str, ty: &str, field: &str, v: Value) {
    scmd(
        w,
        SceneCmd::SetField {
            id: id.into(),
            ty: ty.into(),
            path: f(field),
            value: v,
            gesture: None,
        },
    );
}

fn docs(w: &mut World) -> &mut prism_studio_core::document::Documents {
    w.resource_mut::<Studio>()
        .into_inner()
        .session
        .as_mut()
        .expect("a project")
        .docs_mut()
}

fn lines(a: &str, b: &str) -> (usize, usize) {
    diff_lines(a, b)
}

/// What the check remembers between steps.
#[derive(Resource, Default, Clone)]
struct Memo {
    hall_saved: String,
    hall_before_apply: String,
    prefab_pre_orphan: String,
}

fn memo(w: &World) -> Memo {
    w.get_resource::<Memo>().cloned().unwrap_or_default()
}

fn remember(w: &mut World, f: impl FnOnce(&mut Memo)) {
    let mut m = memo(w);
    f(&mut m);
    w.insert_resource(m);
}

pub fn s8(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    // the zone shows Details (the Studio's page that names the document's history)
    p.act(1, "Details in the zone", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.properties".into(),
        )));
        w.resource_mut::<crate::dock::DockState>().focused = None;
    });
    p.until("the Details page", 10, |w| page_ready(w, pages::DETAILS));
    let write_root = root.to_path_buf();
    let disk_root = root.to_path_buf();
    p.act(2, "write the gate's scenes", move |w, _| {
        w.insert_resource(Memo::default());
        let write = |rel: &str, text: &str| {
            let path = write_root.join(rel);
            let _ = fs::create_dir_all(path.parent().unwrap());
            let _ = fs::write(path, text);
        };
        write(PREFAB, PREFAB_TEXT);
        write(RED, RED_TEXT);
        write(HALL, HALL_TEXT);
        write(GLASS_PREFAB_REL, GLASS_PREFAB);
        write("assets/materials/glass.mat.ron", GLASS_MAT);
        write(GLASS, GLASS_TEXT);
        w.write_message(StudioCommand::OpenDocument {
            rel: HALL.into(),
            line: None,
        });
    });
    // The Hierarchy page: Cmd+Z on the Assets page is the project's undo, on this one the document's.
    p.keys(
        &[KeyCode::ControlLeft, KeyCode::ShiftLeft],
        KeyCode::KeyH,
        4,
    );
    p.until("the Hierarchy page", 10, |w| {
        page_ready(w, crate::pages::HIERARCHY)
    });
    p.until("the hall in the viewport, instances spawned", 240, |w| {
        let r = rt(w);
        r.surface
            && r.built_for.as_ref().is_some_and(|b| b.0 == HALL)
            && r.by_id.contains_key("pedestal_c.lamp")
    });

    // ---- what an instance is on screen ----------------------------------------------------------
    p.act(
        10,
        "the Hierarchy and the viewport show the instances",
        |w, r| {
            let s = st(w);
            let n = s.scene.as_ref().map_or(0, |x| x.entities.len());
            r.ok(
                n == 2 + 3 * 3,
                format!("the hall resolves to {n} entities (2 + 3 instances of 3)"),
            );
            r.ok(
                s.resolution.problems.is_empty(),
                format!("no problem in the hall ({:?})", s.resolution.problems),
            );
            r.ok(
                s.resolution.inside.contains_key("pedestal_a.crystal")
                    && !s.resolution.inside.contains_key("pedestal_a"),
                "what is inside an instance is marked; the instance itself is the scene's own",
            );
            r.ok(
                s.resolution.chains.get("pedestal_a").map(|c| c.len()) == Some(2)
                    && s.resolution.chains.get("pedestal_c").map(|c| c.len()) == Some(1),
                "a is of a variant of the prefab (a chain of two), c of the prefab itself",
            );
            r.ok(
                s.scene
                    .as_ref()
                    .is_some_and(|sc| sc.get("pedestal_a").is_some_and(|e| e.instance.is_some())),
                "the instance keeps its badge (an `of:`) in the resolved scene",
            );
            // (the hall's own entities: a preview or another scene's spawn is not the hall)
            let hall: Vec<Entity> = rt(w).by_id.values().copied().collect();
            let marked: Vec<String> = w
                .query::<(Entity, Option<&Name>, &prism_scene::spawn::SceneInstance)>()
                .iter(w)
                .filter(|(e, ..)| hall.contains(e))
                .map(|(_, n, i)| format!("{:?} of {}", n.map(|n| n.as_str()), i.of))
                .collect();
            r.ok(
                marked.len() == 3,
                format!("three entities carry the instance marker ({marked:?})"),
            );
            r.ok(
                color_of(w, "pedestal_a.crystal") == Some("(0.9, 0.2, 0.25)".into())
                    && color_of(w, "pedestal_c.crystal") == Some("(0.9, 0.9, 0.95)".into()),
                format!(
                    "the variant's `$tint` reaches the crystal of a ({:?}) and not c's ({:?})",
                    color_of(w, "pedestal_a.crystal"),
                    color_of(w, "pedestal_c.crystal")
                ),
            );
            let x = |id: &str| {
                crate::viewport::world_affine(w, entity(w, id))
                    .translation
                    .x
            };
            r.ok(
                (x("pedestal_a") + 2.0).abs() < 1e-3
                    && (x("pedestal_c") - 2.0).abs() < 1e-3
                    && (x("pedestal_a.lamp") + 2.0).abs() < 1e-3,
                "each instance is where `at` puts it, with its prefab's entities under it",
            );
        },
    );
    p.shot(shots, "instances_hall");
    view_shot(p, shots, "instances_hall");

    // ---- Details: what each field is, and where from ---------------------------------------------
    p.act(2, "select a lamp inside an instance", |w, _| {
        select(w, "pedestal_a.lamp")
    });
    p.act(8, "Details tags the fields", |w, r| {
        let v = details_ui::view(w).expect("Details has an entity");
        r.ok(
            v.inst
                .as_ref()
                .is_some_and(|i| !i.is_root && i.host == "pedestal_a" && i.chain.len() == 2),
            "an entity inside an instance has the instance's chain in Details",
        );
        let comp = v
            .comps
            .iter()
            .find(|c| c.short == "PointLight")
            .expect("a light");
        r.ok(
            source_of(&comp.layers, &f("intensity")) == Source::Inherited(PREFAB_ASSET.into()),
            "the lamp's intensity is Inherited from the prefab",
        );
        r.ok(
            source_of(&comp.layers, &f("shadows_enabled")) == Source::Default,
            "a field nothing sets is Default",
        );
        r.ok(!comp.overridden(), "nothing is overridden yet");
        select(w, "pedestal_a");
    });
    p.act(8, "select the instance itself", |w, r| {
        let v = details_ui::view(w).expect("Details has an entity");
        let i = v.inst.as_ref().expect("an instance");
        r.ok(
            i.is_root && i.params.len() == 1 && i.params[0].name == "tint",
            "the instance's root lists the prefab's exposed parameters",
        );
        r.ok(
            i.params[0].source == Source::Inherited(RED_ASSET.into()),
            format!("`tint` comes from the variant ({:?})", i.params[0].source),
        );
        let t = v
            .comps
            .iter()
            .find(|c| c.short == "Transform")
            .expect("a transform");
        r.ok(
            source_of(&t.layers, &f("translation")) == Source::Overridden,
            "the placement of an instance (`at`) is its own override",
        );
    });

    // ---- the overrides: one line each --------------------------------------------------------------
    p.act(2, "override a's lamp", |w, _| {
        let hall = doc_text(w, HALL);
        remember(w, |m| m.hall_saved = hall);
        set(
            w,
            "pedestal_a.lamp",
            "PointLight",
            "intensity",
            Value::Float(9000.0),
        );
    });
    p.act(6, "a's override is one line", |w, r| {
        let before = memo(w).hall_saved;
        let now = doc_text(w, HALL);
        r.ok(
            now.contains("\"lamp:PointLight.intensity\": 9000.0"),
            "the override is a line of the instance's `overrides`",
        );
        r.ok(
            lines(&before, &now) == (0, 3),
            format!(
                "the first override of an instance adds its line and the braces of its block: {:?}",
                lines(&before, &now)
            ),
        );
        r.ok(
            float(w, "pedestal_a.lamp", "PointLight", "intensity") == Some(9000.0)
                && float(w, "pedestal_b.lamp", "PointLight", "intensity") == Some(4000.0),
            "a shows it, b does not",
        );
        select(w, "pedestal_a.lamp");
    });
    p.act(8, "the field is tagged Overridden", |w, r| {
        let v = details_ui::view(w).expect("details");
        let c = v
            .comps
            .iter()
            .find(|c| c.short == "PointLight")
            .expect("light");
        r.ok(
            source_of(&c.layers, &f("intensity")) == Source::Overridden && c.overridden(),
            "an overridden field is tagged Overridden, and so is its component",
        );
        r.ok(
            below_top(&c.layers, &f("intensity")) == Some(Value::Float(4000.0)),
            "and its revert arrow goes back to the prefab's 4000",
        );
        r.ok(
            v.inst.as_ref().is_some_and(|i| i.overrides == 2),
            "the instance counts its overrides: the placement and the lamp",
        );
        set(
            w,
            "pedestal_b.lamp",
            "PointLight",
            "intensity",
            Value::Float(2500.0),
        );
    });
    p.act(6, "c's parameter", |w, r| {
        r.ok(
            float(w, "pedestal_b.lamp", "PointLight", "intensity") == Some(2500.0),
            "b has its own value",
        );
        scmd(
            w,
            SceneCmd::SetParam {
                id: "pedestal_c".into(),
                name: "tint".into(),
                value: Value::Tuple(
                    None,
                    vec![Value::Float(0.2), Value::Float(0.4), Value::Float(1.0)],
                ),
                gesture: None,
            },
        );
    });
    p.act(6, "c's parameter reached the crystal", |w, r| {
        r.ok(
            color_of(w, "pedestal_c.crystal") == Some("(0.2, 0.4, 1.0)".into()),
            "c's `$tint` override colours its crystal",
        );
        r.ok(
            doc_text(w, HALL).contains("\"$tint\": (0.2, 0.4, 1.0)"),
            "an exposed parameter is one line, `$tint`",
        );
        // A revert of a field inside the instance: its line goes (and the block it was alone in).
        let before = doc_text(w, HALL);
        remember(w, |m| m.prefab_pre_orphan = before);
        scmd(
            w,
            SceneCmd::Revert {
                id: "pedestal_b.lamp".into(),
                what: Revert::Field {
                    comp: "PointLight".into(),
                    field: f("intensity"),
                },
            },
        );
    });
    p.act(6, "revert is one line", |w, r| {
        let before = memo(w).prefab_pre_orphan;
        let now = doc_text(w, HALL);
        r.ok(
            !now.contains("2500.0") && lines(&before, &now) == (3, 0),
            format!(
                "the revert took b's line out, with the block it was alone in ({:?})",
                lines(&before, &now)
            ),
        );
        r.ok(
            float(w, "pedestal_b.lamp", "PointLight", "intensity") == Some(4000.0),
            "b is the prefab's again",
        );
        set(
            w,
            "pedestal_b.lamp",
            "PointLight",
            "intensity",
            Value::Float(2500.0),
        );
    });
    p.act(6, "save the hall", |w, _| {
        let _ = docs(w).save(HALL);
        let text = doc_text(w, HALL);
        remember(w, |m| m.hall_saved = text);
    });
    p.shot(shots, "instances_overrides");

    // ---- Apply to prefab ---------------------------------------------------------------------------------
    p.act(2, "Apply a's lamp intensity to the prefab", |w, _| {
        let hall = doc_text(w, HALL);
        remember(w, |m| m.hall_before_apply = hall);
        select(w, "pedestal_a.lamp");
        scmd(
            w,
            SceneCmd::Apply {
                id: "pedestal_a.lamp".into(),
                scope: Scope::Field {
                    comp: "PointLight".into(),
                    field: f("intensity"),
                },
                link: PREFAB_ASSET.into(),
            },
        );
    });
    p.act(
        10,
        "the group moved a line from one file to the other",
        |w, r| {
            let m = memo(w);
            let hall = doc_text(w, HALL);
            let prefab = doc_text(w, PREFAB);
            r.ok(
                lines(&m.hall_before_apply, &hall) == (3, 0) && !hall.contains("9000"),
                format!(
                    "the instance lost its override ({:?})",
                    lines(&m.hall_before_apply, &hall)
                ),
            );
            r.ok(
                prefab.contains("intensity: 9000.0") && lines(PREFAB_TEXT, &prefab) == (1, 1),
                format!(
                    "the prefab changed one line ({:?})",
                    lines(PREFAB_TEXT, &prefab)
                ),
            );
            r.ok(
                studio(w).scene.current.as_deref() == Some(HALL),
                "the hall stays the scene shown (the prefab opened as a tab)",
            );
            r.ok(
                float(w, "pedestal_a.lamp", "PointLight", "intensity") == Some(9000.0)
                    && float(w, "pedestal_c.lamp", "PointLight", "intensity") == Some(9000.0)
                    && float(w, "pedestal_b.lamp", "PointLight", "intensity") == Some(2500.0),
                "a keeps its value, c (no override) follows the prefab, b keeps its own",
            );
        },
    );
    view_shot(p, shots, "instances_applied");
    // Undo from the hall takes both files back, redo puts both again.
    p.keys(&[COMMAND], KeyCode::KeyZ, 4);
    p.act(8, "undo of the group", |w, r| {
        let m = memo(w);
        r.ok(
            doc_text(w, HALL) == m.hall_before_apply,
            "one undo gives the hall its override back",
        );
        r.ok(
            doc_text(w, PREFAB) == PREFAB_TEXT,
            "and the prefab its value: the group is one step across two files",
        );
        r.ok(
            float(w, "pedestal_c.lamp", "PointLight", "intensity") == Some(4000.0),
            "every instance follows the prefab back",
        );
    });
    p.keys(&[COMMAND, KeyCode::ShiftLeft], KeyCode::KeyZ, 4);
    p.act(8, "redo of the group", |w, r| {
        r.ok(
            !doc_text(w, HALL).contains("9000")
                && doc_text(w, PREFAB).contains("intensity: 9000.0"),
            "redo applies it again in both",
        );
    });
    p.act(2, "save both files", |w, _| {
        for (_rel, _res) in docs(w).save_all() {}
    });
    p.act(14, "the diff is the lines meant", move |w, r| {
        let m = memo(w);
        let prefab = disk(&disk_root, PREFAB);
        let hall = disk(&disk_root, HALL);
        r.ok(
            lines(PREFAB_TEXT, &prefab) == (1, 1),
            format!(
                "on disk the prefab differs by one line ({:?})",
                lines(PREFAB_TEXT, &prefab)
            ),
        );
        r.ok(
            lines(&m.hall_saved, &hall) == (3, 0),
            format!(
                "and the hall by the override that left ({:?})",
                lines(&m.hall_saved, &hall)
            ),
        );
        r.ok(
            hall.starts_with("// The hall: three instances.")
                && prefab.starts_with("// The pedestal prefab"),
            "the comments are where they were",
        );
    });

    // ---- editing a prefab updates every open instance -------------------------------------------------------
    p.act(2, "edit the prefab's document", |w, _| {
        let doc = docs(w).get_mut(PREFAB).expect("the prefab is a tab");
        let _ = prism_studio_core::scene::set_field(
            doc,
            "lamp",
            "PointLight",
            &f("range"),
            &Value::Float(12.0),
            None,
        );
    });
    p.act(10, "the instances follow, saved or not", |w, r| {
        r.ok(
            ["pedestal_a", "pedestal_b", "pedestal_c"]
                .iter()
                .all(|i| float(w, &format!("{i}.lamp"), "PointLight", "range") == Some(12.0)),
            "all three show the prefab's new range as soon as its document changes",
        );
    });

    // ---- orphans: the prefab loses what an override addresses ----------------------------------------------------
    p.act(2, "b overrides the crystal's colour", |w, _| {
        set(
            w,
            "pedestal_b.crystal",
            "PrimitiveMesh",
            "color",
            Value::Tuple(
                None,
                vec![Value::Float(0.1), Value::Float(0.8), Value::Float(0.1)],
            ),
        );
    });
    p.act(6, "the prefab loses the component", |w, _| {
        let doc = docs(w).get_mut(PREFAB).expect("the prefab");
        let text = doc.text().to_string();
        remember(w, |m| m.prefab_pre_orphan = text);
        let doc = docs(w).get_mut(PREFAB).expect("the prefab");
        let _ = prism_studio_core::scene::remove_component(doc, "crystal", "PrimitiveMesh");
    });
    p.act(
        10,
        "the override is an orphan, kept and reported",
        |w, r| {
            let orphans: Vec<Address> = st(w)
                .resolution
                .problems_of("pedestal_b")
                .filter_map(|p| match &p.kind {
                    ProblemKind::Orphan { address, .. } => Some(address.clone()),
                    _ => None,
                })
                .collect();
            r.ok(
                orphans.contains(&Address::parse("crystal:PrimitiveMesh.color").unwrap()),
                format!("b's override of the colour is an orphan ({orphans:?})"),
            );
            r.ok(
                doc_text(w, HALL).contains("crystal:PrimitiveMesh.color"),
                "it is still in the file: nothing is silently dropped",
            );
            scmd(w, SceneCmd::CleanOrphans("pedestal_b".into()));
        },
    );
    p.act(8, "clean up, then the prefab is put back", |w, r| {
        r.ok(
            !doc_text(w, HALL).contains("crystal:PrimitiveMesh.color"),
            "the clean-up removes the orphan's line",
        );
        let doc = docs(w).get_mut(PREFAB).expect("the prefab");
        doc.undo();
        let before = memo(w).prefab_pre_orphan;
        r.ok(
            doc_text(w, PREFAB) == before,
            "undo in the prefab gives it its component back",
        );
    });

    // ---- sealed, and a prefab that contains itself ---------------------------------------------------------------
    p.act(4, "a sealed field refuses the override", |w, r| {
        let before = doc_text(w, HALL);
        // The prefab's root is the instance itself.
        select(w, "pedestal_a");
        set(
            w,
            "pedestal_a",
            "PrimitiveMesh",
            "color",
            Value::Tuple(
                None,
                vec![Value::Float(1.0), Value::Float(0.0), Value::Float(0.0)],
            ),
        );
        r.ok(
            doc_text(w, HALL) == before,
            "the prefab sealed its base: the field is not written",
        );
    });
    p.act(8, "Details knows who sealed it", |w, r| {
        let sealed = details_ui::view(w).and_then(|v| v.inst).is_some_and(|i| {
            i.sealed
                .iter()
                .any(|(c, _, by)| c.as_deref() == Some("PrimitiveMesh") && by == PREFAB_ASSET)
        });
        r.ok(sealed, "Details lists the sealed field and who sealed it");
        w.write_message(StudioCommand::OpenDocument {
            rel: PREFAB.into(),
            line: None,
        });
    });
    p.act(
        8,
        "the prefab cannot contain itself or its variant",
        |w, r| {
            r.ok(
                studio(w).scene.current.as_deref() == Some(PREFAB),
                "the prefab is the scene shown",
            );
            let before = doc_text(w, PREFAB);
            scmd(
                w,
                SceneCmd::Instantiate {
                    of: PREFAB_ASSET.into(),
                    parent: None,
                    at: None,
                },
            );
            scmd(
                w,
                SceneCmd::Instantiate {
                    of: RED_ASSET.into(),
                    parent: None,
                    at: None,
                },
            );
            r.ok(
            doc_text(w, PREFAB) == before,
            "an instance of itself, and of a variant of itself, are refused: nothing is written",
        );
        },
    );

    // ---- a variant opened by itself ---------------------------------------------------------------------------------
    p.act(2, "open the variant", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: RED.into(),
            line: None,
        });
    });
    p.act(
        10,
        "the variant resolves to its base with its own patch on top",
        |w, r| {
            let s = st(w);
            let n = s.scene.as_ref().map_or(0, |x| x.entities.len());
            r.ok(
                n == 3 && s.resolution.inside.len() == 3,
                format!("the variant shows its base's entities ({n})"),
            );
            select(w, "lamp");
            set(w, "lamp", "PointLight", "range", Value::Float(8.0));
        },
    );
    p.act(8, "an edit is a line of the variant's own overrides", |w, r| {
        let text = doc_text(w, RED);
        r.ok(
            text.contains("\"lamp:PointLight.range\": 8.0") && lines(RED_TEXT, &text) == (0, 1),
            format!(
                "the variant's patch has one more line ({:?})",
                lines(RED_TEXT, &text)
            ),
        );
        let v = details_ui::view(w).expect("details");
        let comp = v
            .comps
            .iter()
            .find(|c| c.short == "PointLight")
            .expect("light");
        r.ok(
            source_of(&comp.layers, &f("range")) == Source::Overridden
                && below_top(&comp.layers, &f("range")) == Some(Value::Float(12.0)),
            "in the variant's own tab its patch is the top: Overridden, and a revert goes to the prefab's 12",
        );
        scmd(
            w,
            SceneCmd::Revert {
                id: "lamp".into(),
                what: Revert::Field {
                    comp: "PointLight".into(),
                    field: f("range"),
                },
            },
        );
    });
    p.act(8, "back to the variant's own text", |w, r| {
        r.ok(
            doc_text(w, RED) == RED_TEXT,
            "the revert gives the variant's file back byte for byte",
        );
    });

    // ---- material fields: free per instance, or Make unique --------------------------------------------------------------
    p.act(2, "open the glassroom", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: GLASS.into(),
            line: None,
        });
    });
    p.act(
        10,
        "select the pane and override the per-instance field",
        |w, _| {
            select(w, "g");
            scmd(
                w,
                SceneCmd::SetField {
                    id: "g".into(),
                    ty: "Material".into(),
                    path: vec!["instance".into(), "wetness".into()],
                    value: Value::Float(0.35),
                    gesture: None,
                },
            );
        },
    );
    p.act(
        10,
        "Details separates what is free from what needs its own material",
        |w, r| {
            r.ok(
                doc_text(w, GLASS).contains("\"root:Material.instance.wetness\": 0.35"),
                "a per-instance field is an override line like any other",
            );
            let v = details_ui::view(w).expect("details");
            let m = v
                .comps
                .iter()
                .find(|c| c.short == "Material")
                .and_then(|c| c.material.as_ref());
            r.ok(
                m.is_some_and(|m| {
                    m.instances
                        .iter()
                        .any(|(k, v)| k == "wetness" && v.as_f64() == Some(0.35))
                        && m.params.iter().any(|(k, _)| k == "roughness")
                        && !m.unique
                }),
                "`instances:` is free (the batch stays), `params:` needs its own material",
            );
            scmd(
                w,
                SceneCmd::MakeUnique {
                    id: "g".into(),
                    comp: "Material".into(),
                },
            );
        },
    );
    p.act(14, "Make unique", |w, r| {
        let text = doc_text(w, GLASS);
        r.ok(
            text.contains("glassroom.mats/g.mat.ron") && text.contains("wetness"),
            format!(
                "the instance names its own material and keeps its per-instance values ({text})"
            ),
        );
        let v = details_ui::view(w).expect("details");
        r.ok(
            v.comps
                .iter()
                .find(|c| c.short == "Material")
                .and_then(|c| c.material.as_ref())
                .is_some_and(|m| m.unique),
            "Details shows the material as its own now",
        );
    });
    let mats_root = root.to_path_buf();
    p.act(
        8,
        "the child material is a file inheriting the original",
        move |_, r| {
            let child = disk(&mats_root, "assets/glassroom.mats/g.mat.ron");
            r.ok(
                child.contains("parent: \"materials/glass.mat.ron\""),
                format!("`g.mat.ron` inherits the original ({child:?})"),
            );
        },
    );

    // ---- tidy ------------------------------------------------------------------------------------------------------------
    p.act(2, "close the scenes", |w, _| {
        let mut s = w.resource_mut::<Studio>();
        if let Some(sess) = s.session.as_mut() {
            for rel in [HALL, PREFAB, RED, GLASS, GLASS_PREFAB_REL] {
                let _ = sess.docs_mut().close(rel, CloseMode::Discard);
            }
        }
        s.settle_view_mode();
        s.revs.bar += 1;
        s.revs.doc += 1;
    });
    p.act(8, "closed", |_, _| {});
}
