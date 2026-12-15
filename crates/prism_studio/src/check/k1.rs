//! K1 in the scripted check: packages, the local registry and the Marketplace.
//!
//! On the fixture project, with a registry in a temporary `PRISM_HOME` (the check sets it, so the
//! real `~/.prism` is never read or written):
//!
//! * the Marketplace panel lists the published packages as cards, a search, a kind and a tag
//!   filter narrow them, a click opens the details page (versions, changelog, dependencies,
//!   permissions);
//! * **install** from the page: the panel says what it is doing, the project gets `[packages]`
//!   and `prism.lock`, the package's files are copied into the project (`assets/packages/<id>/`,
//!   under the Assets browser's collapsible **Packages** section, each tracked in the catalog with
//!   its origin), the reference pickers list them, a material can reference them and the project
//!   checks clean; the step is in the History and `Cmd+Z` / redo take it away and bring it back;
//! * **update** when a newer version is published: the Installed tab shows the badge and the
//!   button, the lock moves (and moves back on undo);
//! * **remove** takes the package, its lock line and its manifest entry away;
//! * the **lockfile is deterministic**: the same packages installed in another order give the
//!   same bytes;
//! * an **invalid package** is refused with every problem listed, and a **runtime** package
//!   (K3) with "not supported yet" (editor tools arrived with K2: `k2`).

use std::fs;
use std::path::PathBuf;

use prism_studio_core::pkg::Kind;
use prism_studio_core::pkg::install::Op;
use prism_studio_core::pkg::registry::{Registry, home_dir};

use super::*;
use crate::history_ui::HistoryCmd;
use crate::market_ui::{MarketCmd, Tab};
use crate::refs::{self, RefKind};

const MATS: &str = "t.mats";
const KIT: &str = "t.kit";
const LIB: &str = "t.lib";

/// A package folder in `dir` with these files (`package.toml` included).
pub(super) fn make(dir: &Path, toml: &str, files: &[(&str, &str)]) -> PathBuf {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).expect("a package folder");
    fs::write(dir.join("package.toml"), toml).expect("package.toml");
    for (rel, text) in files {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().expect("a parent")).expect("directories");
        fs::write(&p, text).expect("a package file");
    }
    dir.to_path_buf()
}

pub(super) fn toml(id: &str, version: &str, kind: &str, extra: &str) -> String {
    format!(
        "[package]\nid = \"{id}\"\nversion = \"{version}\"\nname = \"Package {id}\"\ndescription = \"The {id} package of the check.\"\nkinds = [\"{kind}\"]\ntags = [\"check\", \"{kind}\"]\n{extra}\n[contents]\nassets = \"assets/\"\n"
    )
}

/// Publishes the folder into the registry of `PRISM_HOME`.
pub(super) fn publish(dir: &Path) -> Result<(), String> {
    let home = home_dir().ok_or("no PRISM_HOME")?;
    let mut reg = Registry::open(&home).map_err(|e| e.to_string())?;
    reg.publish_local(dir)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn publish_mats(tmp: &Path, version: &str) {
    let grid = format!(
        "// grid {version}\n( type: \"rock\", params: ( moss_amount: 0.1 ), textures: ( moss: \"packages/t_mats/textures/g.png\" ) )\n"
    );
    let log = format!("# Changelog\n\n## {version}\n\n- Notes of {version}.\n");
    let png = format!("png {version}");
    let dir = make(
        &tmp.join(format!("src-mats-{version}")),
        &toml(MATS, version, "material-pack", ""),
        &[
            ("assets/materials/grid.mat.ron", &grid),
            ("assets/textures/g.png", &png),
            ("CHANGELOG.md", &log),
        ],
    );
    publish(&dir).expect("publish t.mats");
}

pub(super) fn m(w: &mut World, c: MarketCmd) {
    w.write_message(StudioCommand::Market(c));
}

/// The packages the Browse tab shows cards for.
fn cards(w: &mut World) -> Vec<String> {
    let mut ids: Vec<String> = w
        .query::<&Clickable>()
        .iter(w)
        .filter_map(|c| match &c.command {
            StudioCommand::Market(MarketCmd::Open(Some(id))) => Some(id.clone()),
            _ => None,
        })
        .collect();
    ids.sort();
    ids.dedup();
    // the seed packages (`prism.*`) are in the registry too: the check's own are `t.*`
    ids.retain(|i| i.starts_with("t."));
    ids
}

fn lock_text(root: &Path) -> String {
    fs::read_to_string(root.join("prism.lock")).unwrap_or_default()
}

fn manifest(root: &Path) -> String {
    fs::read_to_string(root.join("Prism.toml")).unwrap_or_default()
}

fn labels(w: &World) -> Vec<String> {
    session(w)
        .timeline()
        .iter()
        .map(|e| e.label.clone())
        .collect()
}

fn last_label(w: &World, needle: &str) -> bool {
    labels(w).last().is_some_and(|l| l.contains(needle))
}

pub(super) fn installed(w: &World) -> Vec<String> {
    session(w)
        .project()
        .packages()
        .iter()
        .map(|p| format!("{} {}", p.id, p.version))
        .collect()
}

/// How many texts on screen contain `needle`.
fn texts(w: &mut World, needle: &str) -> usize {
    let mut q = w.query::<&Text>();
    q.iter(w).filter(|t| t.0.contains(needle)).count()
}

/// How many buttons and rows send a Marketplace command `f` accepts.
fn sends_market(w: &mut World, f: impl Fn(&MarketCmd) -> bool) -> usize {
    let pick = |c: &StudioCommand| matches!(c, StudioCommand::Market(m) if f(m));
    let a = w
        .query::<&crate::ui::StudioButton>()
        .iter(w)
        .filter(|b| pick(&b.0))
        .count();
    let b = w
        .query::<&Clickable>()
        .iter(w)
        .filter(|c| pick(&c.command))
        .count();
    a + b
}

fn undo(w: &mut World) {
    w.write_message(StudioCommand::History(HistoryCmd::UndoProject));
}

fn redo(w: &mut World) {
    w.write_message(StudioCommand::History(HistoryCmd::RedoProject));
}

/// Waits until no package change is pending.
pub(super) fn idle(p: &mut Prog, what: &str) {
    p.until(what, 20, |w| studio(w).market.pending.is_none());
    p.act(6, "settled", |_, _| {});
}

#[derive(Resource)]
struct LockA(String);

#[derive(Resource)]
struct SawBusy(bool);

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());

    // ---- the registry ------------------------------------------------------------------------
    {
        let tmp = tmp.clone();
        p.act(
            2,
            "K1: publish three packages into a temporary registry",
            move |_, r| {
                r.ok(
                    home_dir().is_some_and(|h| h.starts_with(&tmp)),
                    "PRISM_HOME is the check's own directory: the real ~/.prism is not touched",
                );
                publish_mats(&tmp, "1.0.0");
                let kit = make(
                    &tmp.join("src-kit"),
                    &toml(KIT, "1.0.0", "ui-kit", "depends = { \"t.mats\" = \"^1.0\" }\n"),
                    &[
                        (
                            "assets/ui/kit.style.ron",
                            "( tokens: { \"bg\": \"#101020\" }, classes: { \"card\": ( background: \"$bg\" ) } )\n",
                        ),
                        (
                            "assets/ui/widgets/chip.ui.ron",
                            "(\n    version: 1,\n    role: Prefab,\n    name: \"Chip\",\n    entities: [\n        ( id: \"chip\", name: \"Chip\", components: { \"UiWidget\": ( kind: Panel, class: \"card\" ) } ),\n    ],\n)\n",
                        ),
                    ],
                );
                let lib = make(
                    &tmp.join("src-lib"),
                    &format!(
                        "[package]\nid = \"{LIB}\"\nversion = \"1.0.0\"\nname = \"Library\"\ndescription = \"A Gobo library.\"\nkinds = [\"script-library\"]\ntags = [\"check\", \"gobo\"]\n[contents]\nscripts = \"scripts/\"\n"
                    ),
                    &[("scripts/util.gobo", "fn twice(x: i32) -> i32 { x * 2 }\n")],
                );
                r.ok(publish(&kit).is_ok(), "t.kit (depends on t.mats) is published");
                r.ok(publish(&lib).is_ok(), "t.lib (a Gobo library) is published");
                let reg = Registry::open(&home_dir().expect("a home")).expect("the registry");
                r.ok(
                    reg.versions(MATS).len() == 1 && reg.search("t.", None, None).len() >= 3,
                    "the registry lists the three packages (and the seeds)",
                );
            },
        );
    }

    // ---- the Marketplace panel -----------------------------------------------------------------
    p.act(2, "open the Marketplace", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.marketplace".into(),
        )));
    });
    p.until("the Marketplace panel", 15, |w| {
        page_ready(w, pages::MARKETPLACE)
    });
    p.act(10, "Browse lists a card per package", |w, r| {
        let c = cards(w);
        r.ok(
            c == vec![KIT.to_string(), LIB.to_string(), MATS.to_string()],
            format!("three cards ({c:?})"),
        );
        r.ok(
            sends_market(w, |c| {
                matches!(
                    c,
                    MarketCmd::Kind(Some(prism_studio_core::pkg::Kind::Runtime))
                )
            }) == 1,
            "the runtime kind is a filter chip since K3",
        );
        m(w, MarketCmd::Search("lib".into()));
    });
    p.act(8, "a search narrows the cards", |w, r| {
        r.ok(
            cards(w) == vec![LIB.to_string()],
            format!("search 'lib' leaves t.lib ({:?})", cards(w)),
        );
        m(w, MarketCmd::Search(String::new()));
        m(w, MarketCmd::Kind(Some(Kind::UiKit)));
    });
    p.act(8, "a kind filter narrows them", |w, r| {
        r.ok(
            cards(w) == vec![KIT.to_string()],
            format!("kind UI kit leaves t.kit ({:?})", cards(w)),
        );
        m(w, MarketCmd::Kind(None));
        m(w, MarketCmd::Tag(Some("gobo".into())));
    });
    p.act(8, "a tag filter narrows them", |w, r| {
        r.ok(
            cards(w) == vec![LIB.to_string()],
            format!("tag #gobo leaves t.lib ({:?})", cards(w)),
        );
        m(w, MarketCmd::Tag(None));
        m(w, MarketCmd::Open(Some(MATS.into())));
    });
    p.until("the details page", 10, |w| {
        texts(w, "Package t.mats  1.0.0") == 1
    });
    p.act(8, "the details page says what the package is", |w, r| {
        r.ok(
            texts(w, "Notes of 1.0.0") == 1,
            "the changelog of the version",
        );
        r.ok(
            texts(w, "None: it only adds files") == 1,
            "it lists its permissions (none)",
        );
        r.ok(
            texts(w, "Depends on") == 1 && texts(w, "Nothing") >= 1,
            "dependencies: nothing",
        );
        r.ok(
            sends_market(w, |c| matches!(c, MarketCmd::Install { .. })) == 1,
            "one Install button",
        );
    });

    // ---- install -------------------------------------------------------------------------------
    p.act(2, "install t.mats", |w, _| {
        w.insert_resource(SawBusy(false));
        m(
            w,
            MarketCmd::Install {
                id: MATS.into(),
                version: None,
            },
        );
    });
    // the panel says what it is doing before it does it: watch every frame until it is done
    p.until("the busy line, then the install", 10, |w| {
        if texts(w, "Installing t.mats") >= 1 && installed(w).is_empty() {
            w.resource_mut::<SawBusy>().0 = true;
        }
        !installed(w).is_empty()
    });
    p.act(2, "the busy line was on the panel", |w, r| {
        r.ok(
            w.resource::<SawBusy>().0,
            "the panel showed `Installing t.mats…` while nothing was installed yet",
        );
    });
    idle(p, "the install finished");
    {
        let root = root.clone();
        p.act(8, "the project has the package", move |w, r| {
            r.ok(
                installed(w) == vec!["t.mats 1.0.0".to_string()],
                format!("installed ({:?})", installed(w)),
            );
            let man = manifest(&root);
            r.ok(
                man.contains("[packages]") && man.contains("\"t.mats\" = \"^1.0.0\""),
                "Prism.toml has [packages]",
            );
            let lock = lock_text(&root);
            r.ok(
                lock.contains("id = \"t.mats\"") && lock.contains("hash = \"sha256:"),
                "prism.lock pins the version and hash",
            );
            r.ok(
                last_label(w, "Install t.mats 1.0.0"),
                format!("the History has the step ({:?})", labels(w).last()),
            );
            acmd(w, AssetCmd::GoTo(String::new()));
        });
    }
    {
        let root = root.clone();
        p.act(
            10,
            "the files are in the project, in the Packages section of Assets",
            move |w, r| {
                for f in ["materials/grid.mat.ron", "textures/g.png"] {
                    r.ok(
                        root.join("assets/packages/t_mats").join(f).is_file(),
                        format!("assets/packages/t_mats/{f} is a file of the project"),
                    );
                }
                let cat = fs::read_to_string(root.join("assets/catalog.ron")).unwrap_or_default();
                r.ok(
                    cat.contains("packages/t_mats/materials/grid.mat.ron")
                        && cat.contains("package: \"t.mats\"")
                        && cat.contains("version: \"1.0.0\""),
                    "catalog.ron tracks the copy with its origin (t.mats 1.0.0)",
                );
                r.ok(
                    !rows(w).iter().any(|p| p.starts_with("pkg://t.mats")),
                    format!("there is no pkg:// folder for it ({:?})", rows(w)),
                );
                let tree: Vec<(String, usize)> = studio(w)
                    .browser
                    .tree
                    .iter()
                    .map(|t| (t.name.clone(), t.depth))
                    .collect();
                r.ok(
                    tree.iter().any(|(n, d)| n == "Packages" && *d == 1),
                    format!("the tree has a Packages section ({tree:?})"),
                );
                r.ok(
                    !tree.iter().any(|(n, _)| n == "t.mats"),
                    "and it is collapsed: the package is not listed yet",
                );
                acmd(w, AssetCmd::ToggleDir("packages".into()));
            },
        );
    }
    p.act(
        6,
        "the Packages section opens and names the package",
        |w, r| {
            let tree: Vec<String> = studio(w)
                .browser
                .tree
                .iter()
                .map(|t| t.name.clone())
                .collect();
            r.ok(
                tree.iter().any(|n| n == "t.mats"),
                format!("the package is listed by its id ({tree:?})"),
            );
            acmd(w, AssetCmd::ToggleDir("packages".into()));
        },
    );
    p.act(6, "and collapses again", |w, r| {
        let tree: Vec<String> = studio(w)
            .browser
            .tree
            .iter()
            .map(|t| t.name.clone())
            .collect();
        r.ok(
            !tree.iter().any(|n| n == "t.mats"),
            format!("collapsed ({tree:?})"),
        );
        acmd(w, AssetCmd::GoTo("packages/t_mats/materials".into()));
    });
    p.act(10, "its files are listed, ordinary and editable", |w, r| {
        r.ok(
            rows(w)
                .iter()
                .any(|p| p == "packages/t_mats/materials/grid.mat.ron"),
            format!("the package's material is a row ({:?})", rows(w)),
        );
        let badges = w.query::<&crate::assets_ui::PackageBadge>().iter(w).count();
        r.ok(
            badges == 0,
            format!("no read-only package badge on a copy ({badges})"),
        );
        let c = refs::candidates(studio(w), &RefKind::Asset("Material".into()), false);
        r.ok(
            c.iter()
                .any(|c| c.id == "packages/t_mats/materials/grid.mat.ron"),
            "the reference pickers list the package's materials (I6)",
        );
    });
    {
        let root = root.clone();
        p.act(
            2,
            "use it: a material of the project references the package",
            move |_, _| {
                fs::write(
                    root.join("assets/materials/uses_pkg.mat.ron"),
                    "( parent: \"packages/t_mats/materials/grid.mat.ron\", textures: ( moss: \"packages/t_mats/textures/g.png\" ) )\n",
                )
                .expect("a material");
            },
        );
    }
    pause(p, "the watcher sees the new file", 2.0);
    p.act(
        6,
        "the project checks clean with the package copied in",
        |w, r| {
            let kinds = prism_studio_core::kind::KindRegistry::builtin();
            let report = prism_studio_core::check::check_project(session(w).project(), &kinds);
            let bad: Vec<String> = report
                .problems
                .iter()
                .filter(|p| p.message.contains("pkg://"))
                .map(|p| format!("{}: {}", p.code, p.message))
                .collect();
            r.ok(
                bad.is_empty(),
                format!("no problem names a pkg:// reference ({bad:?})"),
            );
            let pk: Vec<String> = report
                .problems
                .iter()
                .filter(|p| p.code.starts_with("packages/"))
                .map(|p| p.message.clone())
                .collect();
            r.ok(
                pk.is_empty(),
                format!("prism check finds nothing wrong with the packages ({pk:?})"),
            );
        },
    );

    // ---- undo and redo ---------------------------------------------------------------------------
    {
        let root = root.clone();
        p.act(2, "Cmd+Z of the install (project undo)", move |w, _| {
            // the material the check wrote is not part of the history
            let _ = fs::remove_file(root.join("assets/materials/uses_pkg.mat.ron"));
            undo(w);
        });
    }
    {
        let root = root.clone();
        p.act(10, "the install is undone", move |w, r| {
            r.ok(
                installed(w).is_empty(),
                format!("no package ({:?})", installed(w)),
            );
            r.ok(!root.join("prism.lock").exists(), "prism.lock is gone");
            r.ok(
                !root.join("assets/packages").exists(),
                "the copies and their folders are gone",
            );
            r.ok(
                !manifest(&root).contains("t.mats"),
                "Prism.toml has no t.mats",
            );
            redo(w);
        });
    }
    {
        let root = root.clone();
        p.act(10, "and redone", move |w, r| {
            r.ok(
                installed(w) == vec!["t.mats 1.0.0".to_string()],
                format!("t.mats is back ({:?})", installed(w)),
            );
            r.ok(
                root.join("assets/packages/t_mats/materials/grid.mat.ron")
                    .is_file(),
                "the copies are back",
            );
        });
    }

    // ---- update --------------------------------------------------------------------------------
    {
        let tmp = tmp.clone();
        p.act(
            2,
            "t.mats 1.1.0 is published; the Installed tab",
            move |w, _| {
                publish_mats(&tmp, "1.1.0");
                m(w, MarketCmd::Tab(Tab::Installed));
            },
        );
    }
    p.until("the update button", 10, |w| {
        sends_market(
            w,
            |c| matches!(c, MarketCmd::Update(Some(id)) if id == MATS),
        ) == 1
    });
    p.act(8, "the badge says what is newer", |w, r| {
        r.ok(
            texts(w, "Installed (1) \u{b7} 1 update") == 1,
            "the tab counts the update",
        );
        r.ok(
            texts(w, "Update to 1.1.0") == 1,
            "the button says to which version",
        );
        m(w, MarketCmd::Update(Some(MATS.into())));
    });
    idle(p, "the update finished");
    {
        let root = root.clone();
        p.act(8, "the lock moved", move |w, r| {
            r.ok(
                installed(w) == vec!["t.mats 1.1.0".to_string()],
                format!("1.1.0 ({:?})", installed(w)),
            );
            r.ok(
                lock_text(&root).contains("version = \"1.1.0\""),
                "prism.lock says 1.1.0",
            );
            r.ok(
                last_label(w, "1.1.0"),
                format!("the History has the step ({:?})", labels(w).last()),
            );
            undo(w);
        });
    }
    p.act(10, "undo goes back to 1.0.0", |w, r| {
        r.ok(
            installed(w) == vec!["t.mats 1.0.0".to_string()],
            format!("1.0.0 again ({:?})", installed(w)),
        );
        redo(w);
    });
    p.act(10, "redo goes to 1.1.0", |w, r| {
        r.ok(
            installed(w) == vec!["t.mats 1.1.0".to_string()],
            "1.1.0 again",
        );
    });

    // ---- remove --------------------------------------------------------------------------------
    p.act(2, "remove t.mats", |w, _| {
        m(w, MarketCmd::Remove(MATS.into()))
    });
    idle(p, "the removal finished");
    {
        let root = root.clone();
        p.act(8, "it is gone", move |w, r| {
            r.ok(
                installed(w).is_empty(),
                format!("nothing installed ({:?})", installed(w)),
            );
            r.ok(
                !root.join("prism.lock").exists(),
                "prism.lock is gone with its last package",
            );
            r.ok(
                !manifest(&root).contains("t.mats"),
                "Prism.toml has no entry",
            );
            r.ok(
                texts(w, "Nothing installed") == 1,
                "the Installed tab says so",
            );
        });
    }

    // ---- the lockfile is deterministic ---------------------------------------------------------
    p.act(2, "install t.kit (it brings t.mats), then t.lib", |w, _| {
        m(
            w,
            MarketCmd::Install {
                id: KIT.into(),
                version: None,
            },
        );
    });
    idle(p, "t.kit installed");
    p.act(2, "t.lib", |w, _| {
        m(
            w,
            MarketCmd::Install {
                id: LIB.into(),
                version: None,
            },
        );
    });
    idle(p, "t.lib installed");
    {
        let root = root.clone();
        p.act(8, "dependencies came with it", move |w, r| {
            let i = installed(w);
            r.ok(
                i == vec![
                    "t.kit 1.0.0".to_string(),
                    "t.lib 1.0.0".to_string(),
                    "t.mats 1.1.0".to_string(),
                ],
                format!("kit, lib and the mats it needs ({i:?})"),
            );
            // the script library is importable: its folder is linked under the scripts root
            let link = session(w).project().scripts_root().join("pkg/t_lib/util.gobo");
            r.ok(
                link.is_file(),
                format!("pkg/t_lib/util.gobo is linked under the scripts root: use pkg::t_lib::util ({})", link.display()),
            );
            // the UI kit: its sheet and prefab are assets of the library
            let found = session(w)
                .with_library(|l| {
                    (
                        l.get("packages/t_kit/ui/kit.style.ron").is_some(),
                        l.get("packages/t_kit/ui/widgets/chip.ui.ron").is_some(),
                    )
                })
                .unwrap_or((false, false));
            r.ok(
                found.0 && found.1,
                "the kit's style sheet and widget prefab are assets",
            );
            w.insert_resource(LockA(lock_text(&root)));
        });
    }
    // remove everything, and install in the other order
    p.act(
        2,
        "remove t.lib and t.kit (t.mats goes with its last user)",
        |w, _| {
            m(w, MarketCmd::Remove(LIB.into()));
        },
    );
    idle(p, "t.lib removed");
    p.act(2, "t.kit", |w, _| m(w, MarketCmd::Remove(KIT.into())));
    idle(p, "t.kit removed");
    p.act(8, "nothing is left", |w, r| {
        r.ok(
            installed(w).is_empty(),
            format!("empty ({:?})", installed(w)),
        );
        m(
            w,
            MarketCmd::Install {
                id: LIB.into(),
                version: None,
            },
        );
    });
    idle(p, "t.lib installed first");
    p.act(2, "then the kit", |w, _| {
        m(
            w,
            MarketCmd::Install {
                id: KIT.into(),
                version: None,
            },
        );
    });
    idle(p, "then t.kit");
    {
        let root = root.clone();
        p.act(8, "the same packages are the same lock", move |w, r| {
            let a = w.remove_resource::<LockA>().expect("the first lock").0;
            let b = lock_text(&root);
            r.ok(
                a == b,
                "installing in another order writes the same prism.lock, byte for byte",
            );
            r.ok(!b.is_empty(), "and it is not empty");
        });
    }

    // ---- invalid and unsupported ------------------------------------------------------------------
    {
        let tmp = tmp.clone();
        p.act(
            2,
            "an invalid package and a runtime package without its crate are refused",
            move |w, r| {
                let bad = make(
                    &tmp.join("src-bad"),
                    "[package]\nid = \"nodot\"\nversion = \"1.0\"\nkinds = [\"toaster\"]\n",
                    &[],
                );
                let e = publish(&bad).expect_err("invalid");
                r.ok(
                    e.contains("not a valid package")
                        && e.contains("publisher.name")
                        && e.contains("toaster"),
                    format!("every problem is listed ({e})"),
                );
                let tool = make(
                    &tmp.join("src-tool"),
                    "[package]\nid = \"t.tool\"\nversion = \"1.0.0\"\nname = \"Tool\"\nkinds = [\"runtime\"]\n[contents]\nrust = \"crate/\"\n",
                    &[("crate/lib.rs", "//\n")],
                );
                let e = publish(&tool).expect_err("a runtime package");
                r.ok(
                    e.contains("the crate has no Cargo.toml"),
                    format!("publish refuses a runtime package without its crate ({e})"),
                );
                let plan = session(w).pkg_plan(&Op::Link { dir: tool.clone() });
                r.ok(
                    plan.as_ref()
                        .is_err_and(|e| e.to_string().contains("the crate has no Cargo.toml")),
                    format!(
                        "linking one is refused too ({:?})",
                        plan.as_ref().err().map(|e| e.to_string())
                    ),
                );
                let plan = session(w).pkg_plan(&Op::Install {
                    id: "t.nothing".into(),
                    req: None,
                });
                r.ok(
                    plan.as_ref()
                        .is_err_and(|e| e.to_string().contains("no package `t.nothing`")),
                    "an unknown package says so",
                );
                // from the panel: the error is shown, nothing changes
                m(
                    w,
                    MarketCmd::Install {
                        id: "t.nothing".into(),
                        version: None,
                    },
                );
            },
        );
    }
    idle(p, "the failed install finished");
    p.act(
        8,
        "the panel shows the error and the project is as it was",
        |w, r| {
            r.ok(
                studio(w)
                    .market
                    .error
                    .as_deref()
                    .is_some_and(|e| e.contains("t.nothing")),
                format!("the error is kept ({:?})", studio(w).market.error),
            );
            r.ok(
                installed(w).len() == 3,
                format!("still three packages ({:?})", installed(w)),
            );
        },
    );

    // leave the fixture project as it was found (the scenarios after this one expect no packages)
    p.act(2, "remove what is left", |w, _| {
        m(w, MarketCmd::Remove(LIB.into()));
    });
    idle(p, "t.lib removed again");
    p.act(2, "and the kit", |w, _| m(w, MarketCmd::Remove(KIT.into())));
    idle(p, "t.kit removed again");
    p.act(6, "no package is left", |w, r| {
        r.ok(
            installed(w).is_empty(),
            format!("clean ({:?})", installed(w)),
        );
        m(w, MarketCmd::Tab(Tab::Browse));
    });
}
