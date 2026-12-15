//! The scripted check of **package assets**: a package's `[contents] assets` are copied into the
//! project, in `assets/packages/<id>/`, and the catalog tracks every copy with its origin.
//!
//! On the fixture project, with a registry of its own, one package `t.assets` goes through:
//!
//! * **install** (from the Marketplace): the files land in `assets/packages/t_assets/`, `catalog.ron`
//!   knows each one (package and version), Assets has a collapsible **Packages** section named
//!   after the package, no `pkg://` folder exists, `prism check` finds nothing wrong, the step is
//!   in the History and one Cmd+Z takes the files, the folders and the catalog entries away;
//! * **update** (1.1.0): a file the person *edited* is kept, one they *deleted* is not brought
//!   back, an untouched one is replaced, a new one arrives, and the catalog follows; one Cmd+Z
//!   goes back to 1.0.0 exactly;
//! * **uninstall**: the untouched files go, the edited one stays as the person's own file (its
//!   origin leaves the catalog), the folders that are empty go, and the project is clean (no
//!   package, no lock, no entry); one Cmd+Z brings it all back.
//!
//! `PRISM_STUDIO_CHECK_ONLY=pkgassets` runs it alone.

use std::fs;
use std::path::PathBuf;

use super::k1::{idle, installed, m, make, publish, toml};
use super::*;
use crate::history_ui::HistoryCmd;
use crate::market_ui::MarketCmd;

const ID: &str = "t.assets";
const DIR: &str = "assets/packages/t_assets";

fn publish_version(tmp: &Path, version: &str) {
    let mat = format!("// material {version}\n( type: \"rock\" )\n");
    let png = format!("png {version}");
    let style = format!("// style {version}\n( tokens: {{}} )\n");
    let mut files: Vec<(String, String)> = vec![
        ("assets/materials/m.mat.ron".into(), mat),
        ("assets/textures/t.png".into(), png),
        ("assets/ui/s.style.ron".into(), style),
        (
            "CHANGELOG.md".into(),
            format!("# Changelog\n\n## {version}\n\n- Notes of {version}.\n"),
        ),
    ];
    if version != "1.0.0" {
        files.push((
            "assets/materials/extra.mat.ron".into(),
            "( type: \"rock\" )\n".into(),
        ));
    }
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let dir = make(
        &tmp.join(format!("src-assets-{version}")),
        &toml(ID, version, "material-pack", ""),
        &refs,
    );
    publish(&dir).expect("publish t.assets");
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_default()
}

fn undo_project(w: &mut World) {
    w.write_message(StudioCommand::History(HistoryCmd::UndoProject));
}

fn redo_project(w: &mut World) {
    w.write_message(StudioCommand::History(HistoryCmd::RedoProject));
}

/// The catalog line of an asset path, if it has one.
fn catalog_line(root: &Path, rel: &str) -> Option<String> {
    read(root, "assets/catalog.ron")
        .lines()
        .find(|l| l.contains(&format!("path: \"{rel}\"")))
        .map(str::to_string)
}

fn tree_names(w: &World) -> Vec<String> {
    studio(w)
        .browser
        .tree
        .iter()
        .map(|t| t.name.clone())
        .collect()
}

fn files_left(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, out);
            } else if let Ok(r) = p.strip_prefix(base) {
                out.push(r.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(&root.join(DIR), &root.join(DIR), &mut out);
    out.sort();
    out
}

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());

    // ---- install ------------------------------------------------------------------------------------
    {
        let tmp = tmp.clone();
        p.act(2, "pkgassets: publish 1.0.0 and install it", move |w, _| {
            publish_version(&tmp, "1.0.0");
            m(
                w,
                MarketCmd::Install {
                    id: ID.into(),
                    version: None,
                },
            );
        });
    }
    idle(p, "pkgassets: the install finished");
    {
        let root = root.clone();
        p.act(
            8,
            "pkgassets: the files are in the project, tracked",
            move |w, r| {
                r.ok(
                    installed(w) == vec![format!("{ID} 1.0.0")],
                    format!("installed ({:?})", installed(w)),
                );
                r.ok(
                    files_left(&root)
                        == vec![
                            "materials/m.mat.ron".to_string(),
                            "textures/t.png".to_string(),
                            "ui/s.style.ron".to_string(),
                        ],
                    format!("the three files are in {DIR}/ ({:?})", files_left(&root)),
                );
                for rel in [
                    "packages/t_assets/materials/m.mat.ron",
                    "packages/t_assets/textures/t.png",
                    "packages/t_assets/ui/s.style.ron",
                ] {
                    let line = catalog_line(&root, rel);
                    r.ok(
                        line.as_deref().is_some_and(|l| {
                            l.contains("package: \"t.assets\"") && l.contains("version: \"1.0.0\"")
                        }),
                        format!("catalog.ron tracks {rel} with its origin ({line:?})"),
                    );
                }
                r.ok(
                    session(w)
                        .timeline()
                        .last()
                        .is_some_and(|e| e.label == "Install t.assets 1.0.0"),
                    format!(
                        "one step in the History ({:?})",
                        session(w).timeline().last().map(|e| &e.label)
                    ),
                );
                // the Assets browser: a collapsible Packages section, no pkg:// folder
                acmd(w, AssetCmd::GoTo(String::new()));
            },
        );
    }
    p.act(6, "pkgassets: the Packages section", |w, r| {
        let names = tree_names(w);
        r.ok(
            names.iter().any(|n| n == "Packages") && !names.iter().any(|n| n == "t.assets"),
            format!("a Packages section, collapsed ({names:?})"),
        );
        let rows: Vec<String> = studio(w)
            .browser
            .rows
            .iter()
            .map(|r| r.path.clone())
            .collect();
        r.ok(
            rows.iter().any(|p| p == "packages") && !rows.iter().any(|p| p.starts_with("pkg://")),
            format!("the root lists `packages`, no pkg:// folder ({rows:?})"),
        );
        acmd(w, AssetCmd::ToggleDir("packages".into()));
    });
    p.act(6, "pkgassets: it opens, named after the package", |w, r| {
        let names = tree_names(w);
        r.ok(
            names.iter().any(|n| n == "t.assets"),
            format!("the package is listed by its id ({names:?})"),
        );
        acmd(w, AssetCmd::ToggleDir("packages".into()));
    });
    p.act(
        6,
        "pkgassets: and collapses again; `prism check`",
        |w, r| {
            let names = tree_names(w);
            r.ok(
                !names.iter().any(|n| n == "t.assets"),
                format!("collapsed ({names:?})"),
            );
            let kinds = prism_studio_core::kind::KindRegistry::builtin();
            let report = prism_studio_core::check::check_project(session(w).project(), &kinds);
            let bad: Vec<String> = report
                .problems
                .iter()
                .filter(|p| {
                    p.code.starts_with("packages/") || p.message.contains("packages/t_assets")
                })
                .map(|p| format!("{}: {}", p.code, p.message))
                .collect();
            r.ok(
                bad.is_empty(),
                format!("`prism check` finds nothing wrong ({bad:?})"),
            );
        },
    );

    // ---- undo and redo of the install ------------------------------------------------------------------
    p.act(2, "pkgassets: Cmd+Z of the install", |w, _| undo_project(w));
    {
        let root = root.clone();
        p.until("pkgassets: the install is undone", 20, move |w| {
            installed(w).is_empty() && !root.join("assets/packages").exists()
        });
    }
    {
        let root = root.clone();
        p.act(
            4,
            "pkgassets: no file, no folder, no catalog entry",
            move |_, r| {
                r.ok(
                    catalog_line(&root, "packages/t_assets/materials/m.mat.ron").is_none()
                        && !read(&root, "assets/catalog.ron").contains("t.assets"),
                    "catalog.ron has nothing of the package",
                );
            },
        );
    }
    p.act(2, "pkgassets: redo", |w, _| redo_project(w));
    {
        let root = root.clone();
        p.until("pkgassets: redone: the files are back", 20, move |w| {
            files_left(&root).len() == 3 && installed(w).len() == 1
        });
    }

    // ---- update: an edit survives, a deletion stays, the rest moves --------------------------------------
    {
        let root = root.clone();
        let tmp = tmp.clone();
        p.act(
            2,
            "pkgassets: edit one file, delete another, publish 1.1.0, update",
            move |w, _| {
                let f = root.join(DIR).join("materials/m.mat.ron");
                let text = fs::read_to_string(&f).unwrap_or_default();
                let _ = fs::write(&f, format!("{text}// my own edit\n"));
                // deleted in the Studio (the catalog forgets the file)
                let _ = w
                    .resource_mut::<Studio>()
                    .session
                    .as_mut()
                    .expect("a project")
                    .delete_assets(&["packages/t_assets/textures/t.png".to_string()]);
                publish_version(&tmp, "1.1.0");
                m(w, MarketCmd::Update(Some(ID.into())));
            },
        );
    }
    idle(p, "pkgassets: the update finished");
    {
        let root = root.clone();
        p.act(
            8,
            "pkgassets: the edit survived, the deletion stayed",
            move |w, r| {
                r.ok(
                    installed(w) == vec![format!("{ID} 1.1.0")],
                    format!("1.1.0 ({:?})", installed(w)),
                );
                let edited = read(&root, &format!("{DIR}/materials/m.mat.ron"));
                r.ok(
                    edited.contains("// my own edit") && edited.contains("material 1.0.0"),
                    "the edited file is exactly as the person left it",
                );
                r.ok(
                    !root.join(DIR).join("textures/t.png").exists(),
                    "the file the person deleted did not come back",
                );
                r.ok(
                    read(&root, &format!("{DIR}/ui/s.style.ron")).contains("style 1.1.0"),
                    "an untouched file moved to 1.1.0",
                );
                r.ok(
                    root.join(DIR).join("materials/extra.mat.ron").is_file(),
                    "a file that is new in 1.1.0 arrived",
                );
                let line = catalog_line(&root, "packages/t_assets/ui/s.style.ron");
                r.ok(
                    line.as_deref()
                        .is_some_and(|l| l.contains("version: \"1.1.0\"")),
                    format!("the catalog follows: {line:?}"),
                );
                r.ok(
                    catalog_line(&root, "packages/t_assets/textures/t.png").is_none(),
                    "the deleted file has no catalog entry",
                );
                undo_project(w);
            },
        );
    }
    {
        let root = root.clone();
        p.until("pkgassets: undo goes back to 1.0.0", 20, move |w| {
            installed(w) == vec![format!("{ID} 1.0.0")]
                && read(&root, &format!("{DIR}/ui/s.style.ron")).contains("style 1.0.0")
        });
    }
    {
        let root = root.clone();
        p.act(4, "pkgassets: exactly as before the update", move |_, r| {
            r.ok(
                !root.join(DIR).join("materials/extra.mat.ron").exists(),
                "the new file is gone again",
            );
            r.ok(
                read(&root, &format!("{DIR}/materials/m.mat.ron")).contains("// my own edit"),
                "the edit is still there",
            );
        });
    }
    p.act(2, "pkgassets: redo the update", |w, _| redo_project(w));
    p.until("pkgassets: redone: 1.1.0", 20, |w| {
        installed(w) == vec![format!("{ID} 1.1.0")]
    });

    // ---- uninstall -----------------------------------------------------------------------------------------
    p.act(2, "pkgassets: uninstall", |w, _| {
        m(w, MarketCmd::Remove(ID.into()))
    });
    idle(p, "pkgassets: the removal finished");
    {
        let root = root.clone();
        p.act(
            8,
            "pkgassets: only the edited file stays; the project is clean",
            move |w, r| {
                r.ok(
                    files_left(&root) == vec!["materials/m.mat.ron".to_string()],
                    format!(
                        "the person's edit is kept, the rest is gone ({:?})",
                        files_left(&root)
                    ),
                );
                let line = catalog_line(&root, "packages/t_assets/materials/m.mat.ron");
                r.ok(
                    line.as_deref().is_some_and(|l| !l.contains("origin")),
                    format!("the kept file is the person's now: no origin ({line:?})"),
                );
                r.ok(
                    !read(&root, "assets/catalog.ron").contains("t.assets")
                        && catalog_line(&root, "packages/t_assets/ui/s.style.ron").is_none(),
                    "no other entry is left in catalog.ron",
                );
                r.ok(
                    installed(w).is_empty()
                        && !root.join("prism.lock").exists()
                        && !read(&root, "Prism.toml").contains(ID),
                    "no package, no lock, no Prism.toml entry",
                );
                undo_project(w);
            },
        );
    }
    {
        let root = root.clone();
        p.until(
            "pkgassets: undo of the removal brings it back",
            20,
            move |w| {
                installed(w) == vec![format!("{ID} 1.1.0")]
                    && root.join(DIR).join("ui/s.style.ron").is_file()
            },
        );
    }
    p.act(2, "pkgassets: remove it again", |w, _| redo_project(w));
    {
        let root = root.clone();
        p.until("pkgassets: removed again", 20, move |w| {
            installed(w).is_empty() && files_left(&root).len() == 1
        });
    }

    // leave the fixture as it was found
    {
        let root = root.clone();
        p.act(2, "pkgassets: remove the kept file", move |w, _| {
            let _ = w
                .resource_mut::<Studio>()
                .session
                .as_mut()
                .expect("a project")
                .delete_assets(&["packages/t_assets/materials/m.mat.ron".to_string()]);
            let _ = fs::remove_dir_all(root.join("assets/packages"));
        });
    }
    {
        let root = root.clone();
        p.act(6, "pkgassets: the fixture is clean", move |w, r| {
            r.ok(
                !root.join("assets/packages").exists() && installed(w).is_empty(),
                "no packages folder, no package",
            );
        });
    }
}
