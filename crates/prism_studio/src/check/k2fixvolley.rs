//! The second K2 bug of the hand test, on a copy of Volley as the user has it: the dungeon the
//! generator wrote references `pkg://prism.prototype-materials/…`. The packages of the project are
//! in Assets (`pkg://<id>` folders at the top), the scene's prefabs resolve, and the materials of
//! the floor and the walls **load** in the viewport (not failed, not missing). The packages come
//! from this repository's `packages/` (published in the check's own registry first).

use std::fs;
use std::path::PathBuf;

use bevy::asset::LoadState;
use bevy_prism::asset::{DynamicMaterial3d, DynamicSurfaceMaterial};

use super::k1::publish;
use super::*;

const DUNGEON: &str = "assets/levels/dungeon.scene.ron";
const MATS: &str = "prism.prototype-materials";

fn pkg_rows(w: &World) -> Vec<String> {
    studio(w)
        .browser
        .rows
        .iter()
        .map(|r| r.path.clone())
        .filter(|p| p.starts_with("pkg://"))
        .collect()
}

/// `(materials, loaded, failed)` of every `DynamicMaterial3d` in the world.
fn material_states(w: &mut World) -> (usize, usize, Vec<String>) {
    let handles: Vec<Handle<DynamicSurfaceMaterial>> = w
        .query::<&DynamicMaterial3d>()
        .iter(w)
        .map(|m| m.0.clone())
        .collect();
    let server = w.resource::<AssetServer>();
    let mut loaded = 0;
    let mut bad = Vec::new();
    for h in &handles {
        match server.load_state(h.id()) {
            LoadState::Loaded => loaded += 1,
            s => bad.push(format!(
                "{} {:?}",
                h.path().map(|p| p.to_string()).unwrap_or_default(),
                s
            )),
        }
    }
    (handles.len(), loaded, bad)
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let Some(src) = super::volley::find() else {
        p.act(1, "no Volley next to the Studio", |_, r| {
            r.ok(true, "Volley not found: its scenario is skipped");
        });
        return;
    };
    let dir = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf())
        .join("k2fixvolley");
    let pkgs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
    let dir_for_check = dir.clone();
    p.act(
        2,
        "K2fix/Volley: publish the packages, copy Volley and open it",
        move |w, r| {
            for id in [MATS, "prism.array-tool", "prism.dungeon-gen"] {
                let done = publish(&pkgs.join(id));
                r.ok(done.is_ok(), format!("{id} is published ({done:?})"));
            }
            let _ = fs::create_dir_all(&dir);
            for e in fs::read_dir(&src).into_iter().flatten().flatten() {
                let name = e.file_name();
                if ["target", ".git", ".beads", "node_modules", ".prism"]
                    .contains(&name.to_string_lossy().as_ref())
                {
                    continue;
                }
                let (from, to) = (e.path(), dir.join(&name));
                if from.is_dir() {
                    super::volley::copy_dir(&from, &to);
                } else {
                    let _ = fs::copy(&from, &to);
                }
            }
            // (`scripts/pkg/` is made by the install: links into the registry, not a folder to copy)
            let _ = fs::remove_dir_all(dir.join("scripts/pkg"));
            // (the packages this check does not publish are not in its registry)
            for f in ["Prism.toml", "prism.lock"] {
                let text =
                    super::volley::relink(&fs::read_to_string(dir.join(f)).unwrap_or_default());
                let text = text.replace("\n[[package]]", "\u{1}[[package]]");
                let kept: Vec<&str> = text
                    .split('\u{1}')
                    .filter(|b| f == "Prism.toml" || !b.contains("tween-extras"))
                    .collect();
                let text = kept.join("\n");
                let text: Vec<&str> = text
                    .lines()
                    .filter(|l| !l.contains("tween-extras"))
                    .collect();
                let _ = fs::write(dir.join(f), text.join("\n") + "\n");
            }
            w.write_message(StudioCommand::OpenProject(dir.clone()));
        },
    );
    p.until("K2fix/Volley: Volley is open", 60, |w| {
        studio(w).is_open() && studio(w).session().is_some_and(|s| s.name() == "volley")
    });
    p.until("K2fix/Volley: the packages are in Assets", 30, |w| {
        pkg_rows(w).iter().any(|r| r == &format!("pkg://{MATS}"))
    });
    p.act(2, "K2fix/Volley: the pkg roots", |w, r| {
        let rows = pkg_rows(w);
        r.ok(
            rows.iter().any(|p| p == &format!("pkg://{MATS}")),
            format!("Assets lists the packages' roots ({rows:?})"),
        );
        w.write_message(StudioCommand::OpenDocument {
            rel: DUNGEON.into(),
            line: None,
        });
    });
    p.until("K2fix/Volley: the dungeon is the scene", 60, |w| {
        studio(w).scene.current.as_deref() == Some(DUNGEON) && studio(w).scene.scene.is_some()
    });
    let mut last = String::new();
    p.until(
        "K2fix/Volley: the dungeon's materials loaded",
        60,
        move |w| {
            let (n, ok, bad) = material_states(w);
            let now = format!("{n} {ok} {bad:?}");
            if now != last {
                eprintln!("K2fix/Volley: materials {now}");
                last = now;
            }
            n > 0 && ok == n
        },
    );
    p.act(10, "K2fix/Volley: the dungeon has materials", |w, r| {
        let (n, ok, bad) = material_states(w);
        r.ok(
            n > 0 && ok == n,
            format!("{ok} of {n} dungeon materials loaded ({bad:?})"),
        );
        let problems: Vec<String> = studio(w)
            .scene
            .resolution
            .problems
            .iter()
            .map(|p| format!("{:?} {:?}", p.host, p.kind))
            .collect();
        r.ok(problems.is_empty(), format!("no problems ({problems:?})"));
    });
    p.act(2, "K2fix/Volley: frame the whole dungeon", |w, _| {
        w.write_message(StudioCommand::Viewport(
            crate::viewport::model::ViewportCmd::Frame(crate::viewport::model::FrameWhat::All),
        ));
    });
    p.act(30, "K2fix/Volley: framed", |_, _| {});
    // The materials of the grid draw with a shader that lives in the package. Prism maps a
    // shader's asset path to a WESL module path (`package::materials::rock`) and `pkg://id/…` is
    // not one, so the pipeline fails (the screenshot shows no floor and a "Pipeline failed"
    // toast): a Prism ask. What this Studio does about it: `prism check` says so, by name.
    {
        let dir = dir_for_check.clone();
        p.act(2, "K2fix/Volley: the render pipeline and `prism check`", move |w, r| {
            let bad: Vec<String> = w
                .resource::<bevy_prism::inspector_core::ErrorLog>()
                .entries()
                .iter()
                .filter(|e| e.message.contains("Pipeline") || e.message.contains("shader"))
                .map(|e| e.message.clone())
                .collect();
            let report = prism_studio_core::check::check_path(
                &dir,
                &prism_studio_core::kind::KindRegistry::builtin(),
            );
            let named: Vec<&str> = report
                .problems
                .iter()
                .filter(|p| p.code == "packages/shader")
                .map(|p| p.message.as_str())
                .collect();
            r.ok(
                bad.is_empty() || !named.is_empty(),
                format!(
                    "a pipeline that fails is named by `prism check` ({} pipeline error(s): {:?}; {} `packages/shader` warning(s))",
                    bad.len(),
                    bad.first(),
                    named.len()
                ),
            );
        });
    }
    p.shot(shots, "k2fix_dungeon");
}
