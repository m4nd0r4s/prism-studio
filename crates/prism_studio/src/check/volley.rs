//! The scripted check of **Volley as a Studio project**: the real Studio window opens a copy of the
//! Volley game's content (its `Prism.toml`, `assets/` and `scripts/`, found next to this repository
//! or at `PRISM_STUDIO_VOLLEY`) and does what the demo walk does.
//!
//! What it shows: `prism check` on the project is clean; the arena scene (a camera, a backdrop, the
//! ship and forty enemies, all instances of prefabs and their variants) resolves without a problem
//! and **spawns in the viewport with its gems and materials**; the game's own components (`Enemy`,
//! `Pad`) are kept and counted, not reported as problems, and **Details shows them by the values
//! they have**; an instance's **override** is one line and one undo step; a data asset of a type
//! only the game knows (`Difficulty`) edits with its **parent's** values inherited; a Prism
//! material opens in the **hosted** Materials panel; the demo scene's **variant**, its **override
//! of a material** and its group are what they should be.
//!
//! Skipped (one note) when no Volley is found. `PRISM_STUDIO_CHECK_ONLY=volley` runs it alone.

use prism_scene::Value;
use prism_scene::resolve::{Source, source_of};
use prism_studio_core::check::check_path;

use super::viewport::{entity, rt, view_shot};
use super::*;
use crate::data_model::DataCmd;
use crate::details_ui;
use crate::hosted::Hosted;
use crate::scene_model::SceneCmd;
use crate::viewport::model::{FrameWhat, ViewportCmd};

const ARENA: &str = "assets/levels/arena.scene.ron";
const DUNGEON: &str = "assets/levels/dungeon.scene.ron";
const GALLERY: &str = "assets/demo/gallery.scene.ron";
const AMBER: &str = "assets/prefabs/enemy_amber.prefab.ron";
const PRACTICE: &str = "assets/demo/practice.data.ron";
const CRYSTAL: &str = "assets/demo/crystal.mat.ron";
const HUD: &str = "assets/ui/hud.ui.ron";
const THEME: &str = "assets/ui/theme.style.ron";
const PROBE: &str = "assets/levels/ui_probe.scene.ron";
const PROBE_REL: &str = "assets/levels/ui_probe.scene.ron";

/// Where Volley is: `PRISM_STUDIO_VOLLEY`, or the sibling checkout.
pub fn find() -> Option<PathBuf> {
    let dir = std::env::var_os("PRISM_STUDIO_VOLLEY")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../volley"));
    dir.join("Prism.toml").is_file().then_some(dir)
}

pub(super) fn copy_dir(from: &Path, to: &Path) {
    let _ = fs::create_dir_all(to);
    for e in fs::read_dir(from).into_iter().flatten().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        // (a symlink is generated: scripts/pkg links to the packages, the copy relinks its own)
        if e.file_type().is_ok_and(|t| t.is_symlink()) {
            continue;
        }
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            let _ = fs::copy(&src, &dst);
        }
    }
}

/// `Prism.toml` and `prism.lock` of Volley into a copy: a linked package is a path from the project
/// (`../prism-studio/packages/..`), which the copy in a temp folder makes the real folder.
pub(super) fn copy_manifests(src: &Path, dir: &Path) {
    for f in ["Prism.toml", "prism.lock"] {
        let text = fs::read_to_string(src.join(f)).unwrap_or_default();
        let _ = fs::write(dir.join(f), relink(&text));
    }
}

/// The path link to the rapier package made absolute, and the lock's pins of the seed packages
/// moved to what this repository ships (Volley's lock pins the versions it last installed).
pub(super) fn relink(text: &str) -> String {
    let pkg = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/prism.physics-rapier");
    let pkg = pkg.canonicalize().unwrap_or(pkg);
    repin(&text.replace(
        "../prism-studio/packages/prism.physics-rapier",
        &pkg.display().to_string(),
    ))
}

/// A lock text with the version and hash of the packages of `packages/` that it pins set to the
/// ones in this repository (a copy of Volley is opened against a registry of these).
fn repin(lock: &str) -> String {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
    let mut out = String::new();
    let mut now: Option<(String, String)> = None;
    for line in lock.lines() {
        let t = line.trim();
        if t == "[[package]]" {
            now = None;
        }
        if let Some(id) = t.strip_prefix("id = \"").and_then(|r| r.strip_suffix('"')) {
            now = prism_studio_core::pkg::Package::load(&packages.join(id))
                .ok()
                .map(|p| (p.manifest.version.to_string(), p.hash.clone()));
        }
        let line = match (&now, t.split_once(" = ")) {
            (Some((v, _)), Some(("version", _))) => format!("version = \"{v}\""),
            (Some((_, h)), Some(("hash", _))) => format!("hash = \"{h}\""),
            _ => line.to_string(),
        };
        out += &line;
        out.push('\n');
    }
    out
}

fn path(p: &str) -> Vec<String> {
    p.split('.').map(str::to_string).collect()
}

fn st(w: &World) -> &crate::scene_model::SceneState {
    &studio(w).scene
}

fn built(w: &World, rel: &str, probe: &str) -> bool {
    let r = rt(w);
    r.surface && r.built_for.as_ref().is_some_and(|b| b.0 == rel) && r.by_id.contains_key(probe)
}

fn look(w: &mut World) -> (usize, usize) {
    let mut q = w.query::<(
        &prism_scene::spawn::SceneEntityId,
        Option<&Mesh3d>,
        Option<&bevy_prism::asset::DynamicMaterial3d>,
    )>();
    let (mut meshes, mut materials) = (0, 0);
    for (_, m, d) in q.iter(w) {
        meshes += usize::from(m.is_some());
        materials += usize::from(d.is_some());
    }
    (meshes, materials)
}

fn scene_set(w: &mut World, id: &str, ty: &str, field: &str, v: Value) {
    w.write_message(StudioCommand::Scene(SceneCmd::SetField {
        id: id.into(),
        ty: ty.into(),
        path: path(field),
        value: v,
        gesture: None,
    }));
}

fn open(w: &mut World, rel: &str) {
    w.write_message(StudioCommand::OpenDocument {
        rel: rel.into(),
        line: None,
    });
}

fn select(w: &mut World, id: &str) {
    w.write_message(StudioCommand::Scene(SceneCmd::Select {
        id: id.into(),
        extend: false,
        range: false,
    }));
}

/// Where a widget with this `Name` is: its centre and its size, in the window's pixels.
fn laid_out(w: &mut World, id: &str) -> Option<(Vec2, Vec2)> {
    // by `Name` (the widgets' `TestId`s exist only in the harness build)
    let mut q = w.query::<(&Name, &ComputedNode, &UiGlobalTransform)>();
    q.iter(w)
        .find(|(n, ..)| n.as_str() == id)
        .map(|(_, n, t)| (t.translation, n.size()))
}

/// A text remembered between two steps.
#[derive(Resource)]
struct Before(String);

/// The steps. `tmp` is the check's temporary directory (removed at the end).
/// No extension has trapped or failed while running, and the overlays (the Rapier collider shapes)
/// were drawn and stayed far under the call budget. The cost is printed: the scenario's report
/// carries it.
pub fn no_ext_trap(p: &mut Prog, what: &'static str) {
    p.until("an overlay was drawn", 200, |w| {
        w.get_non_send::<crate::ext_ui::ExtState>()
            .is_some_and(|s| s.overlay_cost.draws > 0)
    });
    p.act(6, "no extension trapped", move |w, r| {
        let Some(st) = w.get_non_send::<crate::ext_ui::ExtState>() else {
            r.ok(false, "the extension host is there");
            return;
        };
        let runtime: Vec<String> = st
            .host
            .problems()
            .iter()
            .filter(|p| p.runtime)
            .map(|p| format!("{}: {}", p.ext, p.message))
            .collect();
        r.ok(
            runtime.is_empty(),
            format!("with {what} open no extension failed while running ({runtime:?})"),
        );
        let c = st.overlay_cost;
        eprintln!(
            "[ext cost] {what}: overlays drawn {} times, last {:.1} ms, worst {:.1} ms",
            c.draws,
            c.last.as_secs_f64() * 1e3,
            c.worst.as_secs_f64() * 1e3
        );
        r.ok(
            c.worst.as_millis() < 150,
            format!(
                "the overlays cost {:.1} ms at worst (under 150 ms, budget 400)",
                c.worst.as_secs_f64() * 1e3
            ),
        );
    });
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, tmp: &Path) {
    let Some(src) = find() else {
        p.act(1, "no Volley next to the Studio", |_, r| {
            r.ok(true, "Volley not found: its scenario is skipped");
        });
        return;
    };
    let dir = tmp.join("volley");
    {
        let dir = dir.clone();
        p.act(2, "copy Volley's content", move |w, r| {
            copy_dir(&src.join("assets"), &dir.join("assets"));
            copy_dir(&src.join("scripts"), &dir.join("scripts"));
            copy_manifests(&src, &dir);
            // a project is a Cargo package; the copy needs no code, only the manifest's name
            let _ = fs::write(
                dir.join("Cargo.toml"),
                "[package]\nname = \"volley\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            );
            let report = check_path(&dir, &prism_studio_core::kind::KindRegistry::builtin());
            r.ok(
                // (the copy has no code: no wiring, no generated crate; the pkg shader is a Prism ask)
                report.errors() == 0
                    && report.problems.iter().all(|p| {
                        matches!(
                            p.code.as_str(),
                            "packages/runtime-wiring"
                                | "packages/runtime-crate"
                                | "packages/shader"
                                | "refs/not-scanned"
                        )
                    }),
                format!(
                    "`prism check` on Volley is clean ({:?})",
                    report
                        .problems
                        .iter()
                        .map(|p| (&p.code, &p.message))
                        .collect::<Vec<_>>()
                ),
            );
            w.write_message(StudioCommand::OpenProject(dir.clone()));
        });
    }
    p.until("Volley and the Assets page", 60, |w| {
        studio(w).is_open() && page_ready(w, crate::pages::ASSETS)
    });
    p.act(6, "the project", |w, r| {
        r.ok(
            studio(w).session().is_some_and(|s| s.name() == "volley"),
            "the project that opened is Volley",
        );
        r.ok(
            studio(w).browser.dir.is_empty() && studio(w).browser.query.is_empty(),
            "the asset browser starts at the root of the new project, not in the last project's folder",
        );
        let rows = rows(w);
        let shown = format!("{} rows, the first {:?}", rows.len(), &rows[..rows.len().min(6)]);
        let has = |end: &str| rows.iter().any(|r| r.ends_with(end));
        r.ok(
            ["levels", "prefabs", "data", "materials", "demo"].iter().all(|d| has(d)),
            format!("the asset browser lists the folders: levels, prefabs, data, materials, demo ({shown})"),
        );
    });
    p.shot(shots, "volley_assets");

    // ---- the arena ----------------------------------------------------------------------------
    p.act(2, "open the arena", |w, _| open(w, ARENA));
    p.keys(
        &[KeyCode::ControlLeft, KeyCode::ShiftLeft],
        KeyCode::KeyH,
        4,
    );
    p.until("the arena in the viewport", 400, |w| {
        built(w, ARENA, "enemy_4_7")
    });
    p.act(12, "the arena is what the game loads", |w, r| {
        let s = st(w);
        let n = s.scene.as_ref().map_or(0, |x| x.entities.len());
        r.ok(
            n == 45,
            format!("the arena resolves to {n} entities (camera, backdrop, ship, director, group, 40 enemies; the HUD is a UI document now)"),
        );
        r.ok(
            s.resolution.problems.is_empty(),
            format!("no problem in the arena ({:?})", s.resolution.problems),
        );
        r.ok(
            s.spawn.problems.is_empty(),
            format!("nothing failed to spawn ({:?})", s.spawn.problems),
        );
        r.ok(
            s.spawn.foreign.len() == 168,
            format!(
                "the game's own components (40 Enemy, the ship's Pad, the Ship and Director behaviours, the camera marker, and the Rapier body, collider and groups of 40 enemies and the ship: the copy has no package code) are kept and counted, not reported ({})",
                s.spawn.foreign.len()
            ),
        );
        r.ok(
            s.resolution.chains.get("enemy_2_5").map(|c| c.len()) == Some(2),
            "an enemy is of a row variant of the enemy prefab (a chain of two)",
        );
        let (meshes, materials) = look(w);
        r.ok(
            meshes >= 42 && materials >= 42,
            format!("the gems, the ship and the backdrop have a mesh and a material ({meshes}, {materials})"),
        );
    });
    // the scene is where the behaviours are: the ship has its `Ship` from the prefab, the director
    // entity its `Director`, and Details shows both with their script
    for (id, short) in [("ship", "Ship"), ("director", "Director")] {
        p.act(
            2,
            "select an entity that carries a behaviour",
            move |w, _| select(w, id),
        );
        p.until("Details shows its behaviour", 20, move |w| {
            details_ui::view(w).is_some_and(|v| v.comps.iter().any(|c| c.short == short))
        });
        p.act(4, "the behaviour is the scene's", move |w, r| {
            let v = details_ui::view(w).unwrap();
            let site = v
                .comps
                .iter()
                .find(|c| c.short == short)
                .and_then(|c| c.script.clone());
            r.ok(
                site.as_ref().is_some_and(|s| s.rel.ends_with(".gobo")),
                format!("{id}: Details shows the behaviour `{short}` the scene gives it, with its script ({site:?})"),
            );
        });
    }
    p.act(6, "the bars and the toolbar keep to their lines", |w, r| {
        // the visual nits of the first Volley session: the snap steps on a loose line, the view
        // bar's Frame on a second line, the project bar's Build cut short
        let snap = laid_out(w, "studio.viewport.snap_group");
        let view = laid_out(w, "studio.viewport.toolbar");
        r.ok(
            snap.is_some_and(|s| s.1.x > 0.0 && s.1.y > 0.0),
            format!("the snap toggle and its three steps are one group ({snap:?})"),
        );
        let stage = laid_out(w, "studio.viewport.stage");
        r.ok(
            view.zip(stage)
                .is_some_and(|(v, s)| v.1.y < s.1.y && v.1.x <= s.1.x),
            format!("the toolbar overlay fits inside the stage ({view:?} in {stage:?})"),
        );
        let line = match (
            laid_out(w, "studio.top.play"),
            laid_out(w, "studio.top.chip"),
        ) {
            (Some(a), Some(b)) => Some((a.0.y - b.0.y).abs() < 6.0),
            _ => None,
        };
        r.ok(
            line == Some(true),
            format!(
                "the top bar's Play and its state chip share a line ({:?} {:?})",
                laid_out(w, "studio.top.play"),
                laid_out(w, "studio.top.chip")
            ),
        );
    });
    p.shot(shots, "volley_arena");
    view_shot(p, shots, "volley_arena");
    p.act(2, "Frame the whole scene", |w, _| {
        w.write_message(StudioCommand::Viewport(ViewportCmd::Frame(FrameWhat::All)));
    });
    p.act(14, "framed", |w, r| {
        let d = rt(w).cam.distance;
        r.ok(
            d.is_finite() && d > 1.0,
            format!("Frame fits the arena ({d:.1} away)"),
        );
    });

    // ---- an instance: Details and an override ---------------------------------------------------
    p.act(2, "select an enemy", |w, _| select(w, "enemy_0_3"));
    p.act(
        8,
        "Details shows a component the Studio does not know",
        |w, r| {
            let v = details_ui::view(w).expect("Details has an entity");
            let enemy = v.comps.iter().find(|c| c.short == "Enemy");
            r.ok(
                enemy.is_some_and(|c| c.ty.is_ok()),
                "the game's `Enemy` is shown by the values it has, not as an error",
            );
            if let Some(c) = enemy {
                r.ok(
                    source_of(&c.layers, &path("col")) == Source::Overridden,
                    "the column is this instance's own override",
                );
                r.ok(
                    source_of(&c.layers, &path("row"))
                        == Source::Inherited("prefabs/enemy_cyan.prefab.ron".into()),
                    "the row comes from the variant",
                );
            }
            let before = doc_text(w, ARENA);
            w.insert_resource(Before(before));
            scene_set(w, "enemy_0_3", "Enemy", "col", Value::Int(5));
        },
    );
    p.act(8, "the override is one line", |w, r| {
        let before = w.resource::<Before>().0.clone();
        let now = doc_text(w, ARENA);
        r.ok(
            prism_doc::diff_lines(&before, &now) == (1, 1) && now.contains("\"root:Enemy.col\": 5"),
            "changing the column of one instance is one line of the arena",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "undone", |w, r| {
        let before = w.resource::<Before>().0.clone();
        r.ok(
            doc_text(w, ARENA) == before,
            "one undo takes the override back",
        );
    });
    p.shot(shots, "volley_overrides");

    // ---- a variant by itself -----------------------------------------------------------------
    p.act(2, "open a variant", |w, _| open(w, AMBER));
    p.until("the variant", 400, |w| {
        rt(w).built_for.as_ref().is_some_and(|b| b.0 == AMBER)
    });
    p.act(8, "the variant is a base and a patch", |w, r| {
        let s = st(w);
        r.ok(
            s.resolution.problems.is_empty(),
            format!("the variant resolves ({:?})", s.resolution.problems),
        );
        let text = doc_text(w, AMBER);
        r.ok(
            text.contains("base: \"prefabs/enemy.prefab.ron\"")
                && text.contains("\"root:ShapeMesh.shape\""),
            "it names its base and overrides the gem and the material only",
        );
    });

    // ---- a data asset with a parent -----------------------------------------------------------
    p.act(2, "open the practice data asset", |w, _| open(w, PRACTICE));
    p.until("the data asset", 200, |w| {
        let registry = w.resource::<AppTypeRegistry>().read();
        studio(w).data_view(&registry).is_some()
    });
    p.act(8, "a child lists what it changes", |w, r| {
        let registry = w.resource::<AppTypeRegistry>().read();
        let v = studio(w).data_view(&registry).expect("a data view");
        let comp = v.comp.as_ref().expect("fields");
        r.ok(
            source_of(&comp.layers, &path("lives")) == Source::Overridden,
            "`lives` is this file's own",
        );
        r.ok(
            source_of(&comp.layers, &path("points_per_row"))
                == Source::Inherited("data/difficulty/normal.data.ron".into()),
            "`points_per_row` is inherited from normal",
        );
        r.ok(
            comp.value.at(&path("speed_mult")) == Some(&Value::Float(1.0)),
            "and the effective value of what the child leaves out is the parent's",
        );
    });
    p.act(2, "edit the number of lives", |w, _| {
        let before = doc_text(w, PRACTICE);
        w.insert_resource(Before(before));
        w.write_message(StudioCommand::Data(DataCmd::SetField {
            path: path("lives"),
            value: Value::Int(5),
            gesture: None,
        }));
    });
    p.act(8, "one line", |w, r| {
        let before = w.resource::<Before>().0.clone();
        let now = doc_text(w, PRACTICE);
        r.ok(
            prism_doc::diff_lines(&before, &now) == (1, 1) && now.contains("lives: 5"),
            "the edit is one line of the data asset",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.shot(shots, "volley_data");

    // ---- a material in the hosted panel --------------------------------------------------------
    p.act(2, "open the crystal material", |w, _| open(w, CRYSTAL));
    p.until("the material loads in the Edit World", 400, |w| {
        w.resource::<Hosted>()
            .info(CRYSTAL)
            .is_some_and(|i| i.loaded)
            && w.resource::<Hosted>().material_id(CRYSTAL).is_some()
    });
    p.act(8, "the Materials panel edits it", |w, r| {
        let id = w.resource::<Hosted>().material_id(CRYSTAL);
        let model = w.resource::<bevy_prism::inspector_core::InspectorModel>();
        let entry = id.and_then(|id| model.materials.iter().find(|m| m.id == id));
        r.ok(
            entry.is_some_and(|m| m.params.iter().any(|p| p.name == "glow")),
            "the demo material is a variant of the game's shard, and the panel lists its glow",
        );
    });
    p.shot(shots, "volley_material");

    // ---- the demo scene ----------------------------------------------------------------------
    p.act(2, "open the gallery", |w, _| open(w, GALLERY));
    p.until("the gallery in the viewport", 400, |w| {
        built(w, GALLERY, "boss")
    });
    p.act(12, "the demo scene", |w, r| {
        let s = st(w);
        let n = s.scene.as_ref().map_or(0, |x| x.entities.len());
        r.ok(
            n == 12 && s.resolution.problems.is_empty() && s.spawn.problems.is_empty(),
            format!("the gallery resolves and spawns: {n} entities, no problem"),
        );
        let scale = w
            .get::<Transform>(entity(w, "boss"))
            .map(|t| t.scale.x)
            .unwrap_or(0.0);
        r.ok(
            (scale - 2.2).abs() < 1e-4,
            format!("the boss variant is bigger than an enemy ({scale})"),
        );
        let parent = w.get::<ChildOf>(entity(w, "gem_cyan")).map(|c| c.parent());
        r.ok(
            parent == Some(entity(w, "gallery")),
            "the gems are children of the group: move the group and they follow",
        );
        r.ok(
            s.resolution.chains.get("boss").map(|c| c.len()) == Some(2),
            "the boss is an instance of a variant of the enemy prefab",
        );
    });
    p.act(2, "select the group", |w, _| select(w, "gallery"));
    p.act(8, "the group in the viewport", |_, _| {});
    p.shot(shots, "volley_gallery");
    view_shot(p, shots, "volley_gallery");

    // ---- the extensions on Volley's biggest level ------------------------------------------------
    p.act(2, "open the dungeon (880 entities, 150 KB)", |w, _| {
        open(w, DUNGEON)
    });
    p.until("the dungeon in the viewport", 600, |w| {
        built(w, DUNGEON, "floor")
    });
    no_ext_trap(p, "Volley's dungeon");

    // ---- G3+U1: the UI kinds ------------------------------------------------------------------
    p.act(2, "open the HUD document", |w, _| open(w, HUD));
    // U2: a UI document opens in the visual editor; the Text toggle is the text view
    p.until(
        "the HUD document is the active one, in the UI editor",
        100,
        |w| {
            studio(w)
                .session()
                .and_then(|s| s.docs().active())
                .is_some_and(|a| a == HUD)
                && studio(w).view.mode == crate::model::ViewMode::Ui
        },
    );
    p.act(2, "switch to the text view", |w, _| {
        w.write_message(StudioCommand::SetViewMode(crate::model::ViewMode::Text));
    });
    p.until("the HUD document is shown as text", 40, |w| {
        studio(w).view.mode == crate::model::ViewMode::Text
    });
    p.act(6, "a UI document is an asset of its own kind", |w, r| {
        use prism_studio_core::kind::kinds;
        let kind_of = |w: &World, rel: &str| {
            studio(w)
                .session()
                .and_then(|s| s.docs().get(rel).and_then(|d| d.kind().cloned()))
        };
        r.ok(
            kind_of(w, HUD) == Some(kinds::UI),
            "hud.ui.ron is a UI document (kind Ui)",
        );
        r.ok(
            crate::browser::kind_name(&kinds::UI) == "UI document"
                && crate::browser::kind_name(&kinds::STYLE) == "Style sheet",
            "the browser names the kinds",
        );
        r.ok(
            crate::browser::kind_icon(&kinds::UI) != bevy_prism::inspector::fonts::Icon::File
                && crate::browser::kind_icon(&kinds::STYLE)
                    != bevy_prism::inspector::fonts::Icon::File,
            "and gives them an icon of their own",
        );
        r.ok(
            prism_studio_core::editor::Lang::of(HUD).is_highlighted(),
            "the text view colours it as RON",
        );
        let reg = prism_studio_core::kind::KindRegistry::builtin();
        r.ok(
            reg.kind_of(THEME) == Some(kinds::STYLE),
            "theme.style.ron is a style sheet (kind Style)",
        );
    });
    p.shot(shots, "volley_ui_text");
    // a game's UI roots in a scene never draw in the Edit World (they would cover the Studio)
    {
        let probe = dir.join(PROBE);
        p.act(2, "a scene with a UI root", move |w, _| {
            let _ = fs::write(
                &probe,
                "(version: 1, role: Level, name: \"Probe\", entities: [\n\
                 ( id: \"panel\", name: \"Panel\", components: { \"Node\": ( width: Percent(100.0), height: Percent(100.0) ) } ),\n\
                 ( id: \"label\", name: \"Label\", parent: \"panel\", components: { \"Text\": ( \"HUD\" ) } ),\n\
                 ])",
            );
            open(w, PROBE_REL);
        });
    }
    p.until("the probe in the viewport", 400, |w| {
        built(w, PROBE_REL, "label")
    });
    p.act(6, "its UI root is hidden in the Edit World", |w, r| {
        let panel = entity(w, "panel");
        r.ok(
            w.get::<Visibility>(panel) == Some(&Visibility::Hidden),
            "the UI root of a scene is hidden: the game's UI does not paint over the Studio window",
        );
        r.ok(
            w.get::<Node>(panel).is_some() && w.get::<ChildOf>(entity(w, "label")).is_some(),
            "but it is in the tree, with its child",
        );
    });

    // ---- close ---------------------------------------------------------------------------------
    p.act(2, "close the project", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 40, |w| !studio(w).is_open());
}
