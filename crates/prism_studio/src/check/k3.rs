//! The scripted check of **K3, runtime packages**, on a copy of Volley (the real game, built by a
//! real `cargo build`): a package of kind `runtime` ships Rust that runs in the game.
//!
//! * Install `prism.tween-extras` from the Marketplace: the confirmation says it runs native code
//!   and what its crate depends on; the real click on "Install and rebuild" writes Prism.toml,
//!   prism.lock and the generated `prism_packages` crate (one History step) and rebuilds.
//! * After the rebuild the package's reflected component `Bob` is in Add Component (the schema was
//!   dumped again) and its Gobo module `tweenx` completes and hovers in a script, with no
//!   duplicate-interface error although the game also writes `scripts/host.goboi`.
//! * Play runs it: the running world has the gems of the menu with `Bob`.
//! * The lock's hash covers the Rust sources: a changed line is a mismatch `prism check` names.
//! * A package for another Bevy, Gobo or Prism is refused with the versions.
//! * Removing it regenerates an empty crate, takes the link away, and Undo brings it all back.
//!
//! The packages come from this repository's `packages/` (published in the check's own registry).
//! The build uses Volley's own `target/` so that Bevy is not compiled again.

use std::fs;
use std::path::PathBuf;

use prism_studio_core::pkg::native;
use prism_studio_core::pkg::registry::home_dir;

use super::k1::{make, publish};
use super::k2fix::sending;
use super::*;
use crate::code::testing as ed;
use crate::market_ui::{MarketCmd, Tab};

const ID: &str = "prism.tween-extras";
const PROBE: &str = "scripts/k3probe.gobo";
const PROBE_TEXT: &str = "use ecs::Entity\nuse tweenx\nuse pkg::prism_tween_extras::juice\n\nfn probe(e: Entity) {\n    juice::float_in(e, 0.4, 0.2)\n    tweenx::bob(e, 0.2, 0.5)\n}\n";

fn lock(root: &Path) -> String {
    fs::read_to_string(root.join("prism.lock")).unwrap_or_default()
}

fn gen_cargo(root: &Path) -> String {
    fs::read_to_string(root.join(native::GEN_DIR).join("Cargo.toml")).unwrap_or_default()
}

fn has_bob(w: &mut World) -> bool {
    crate::details_ui::picker_entries(w)
        .iter()
        .any(|e| e.short == "Bob" && crate::add_dialog::group_of(e) == "Game")
}

fn confirm_yes(w: &mut World) -> Option<Entity> {
    sending(w, |c| {
        matches!(c, StudioCommand::Market(MarketCmd::Confirm))
    })
}

fn idle_build(w: &World) -> bool {
    !studio(w).session().is_some_and(|s| s.build_running())
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let Some(src) = super::volley::find() else {
        p.act(1, "no Volley next to the Studio", |_, r| {
            r.ok(true, "Volley not found: its scenario is skipped");
        });
        return;
    };
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    let dir = tmp.join("k3volley");
    let pkgs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");

    // ---- a copy of Volley without the package -------------------------------------------------
    {
        let (dir, src, pkgs) = (dir.clone(), src.clone(), pkgs.clone());
        p.act(
            2,
            "K3: publish the packages, copy Volley and open it",
            move |w, r| {
                for id in [
                    "prism.prototype-materials",
                    "prism.array-tool",
                    "prism.dungeon-gen",
                    ID,
                ] {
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
                // the copy builds from where it is: Volley's relative path dependencies are absolute
                let parent = src
                    .canonicalize()
                    .ok()
                    .and_then(|p| p.parent().map(Path::to_path_buf));
                if let Some(parent) = parent {
                    let text = fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
                    let text =
                        text.replace("path = \"../", &format!("path = \"{}/", parent.display()));
                    let _ = fs::write(dir.join("Cargo.toml"), text);
                }
                // without the package: Prism.toml, prism.lock, and the scripts that use it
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
                let bullets =
                    fs::read_to_string(dir.join("scripts/bullets.gobo")).unwrap_or_default();
                let bullets = bullets
                    .replace("use tweenx\n", "")
                    .replace("    tweenx::pop(b, 0.3, 0.12)\n", "");
                let _ = fs::write(dir.join("scripts/bullets.gobo"), bullets);
                let _ = fs::write(dir.join(PROBE), PROBE_TEXT);
                // the build goes to Volley's own target dir (Bevy is compiled there already)
                if let Some(t) = src.join("target").to_str() {
                    unsafe { std::env::set_var("CARGO_TARGET_DIR", t) };
                }
                unsafe { std::env::remove_var("VOLLEY_NO_MENU") };
                w.write_message(StudioCommand::OpenProject(dir.clone()));
            },
        );
    }
    p.until("K3: Volley is open", 60, |w| {
        studio(w).is_open() && studio(w).session().is_some_and(|s| s.name() == "volley")
    });
    p.act(
        4,
        "K3: the package is not in the project, nor is the generated crate",
        {
            let dir = dir.clone();
            move |_, r| {
                r.ok(!lock(&dir).contains(ID), "prism.lock does not have it");
                r.ok(
                    !gen_cargo(&dir).contains("prism_tween_extras"),
                    "the generated crate (Volley's other runtime package, the Rapier one) does not have it",
                );
            }
        },
    );

    // ---- install: the confirmation, then the real click -----------------------------------------
    p.act(2, "K3: open the Marketplace and install", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.marketplace".into(),
        )));
        w.write_message(StudioCommand::Market(MarketCmd::Tab(Tab::Browse)));
        w.write_message(StudioCommand::Market(MarketCmd::Install {
            id: ID.into(),
            version: None,
        }));
    });
    p.until("K3: it asks before running native code", 30, |w| {
        studio(w).market.confirm.is_some() && confirm_yes(w).is_some()
    });
    p.act(4, "K3: the question says what it is", {
        let dir = dir.clone();
        move |w, r| {
            let q = studio(w).market.confirm.clone().expect("a question");
            let asked = w
                .query::<&crate::ui::StudioButton>()
                .iter(w)
                .filter(|b| matches!(b.0, StudioCommand::Market(MarketCmd::Confirm)))
                .count();
            r.ok(asked == 1, format!("it asks once ({asked})"));
            let said = q.lines.join("\n");
            r.ok(
                said.contains("runs native code in your game")
                    && said.contains("prism_tween_extras"),
                format!("it says native code, and which crate ({said:?})"),
            );
            r.ok(
                said.contains("bevy_gobo 0.0") && said.contains("gobo 0.0"),
                "it lists what the crate depends on",
            );
            r.ok(
                !lock(&dir).contains(ID) && !gen_cargo(&dir).contains("prism_tween_extras"),
                "nothing was installed or written before the yes",
            );
        }
    });
    p.shot(shots, "k3_confirm");
    super::i6::real_click(p, "Install and rebuild", confirm_yes);
    {
        let dir = dir.clone();
        p.until(
            "K3: installed: the lock, the generated crate and the build",
            60,
            move |w| {
                lock(&dir).contains(ID)
                    && gen_cargo(&dir).contains("prism_tween_extras")
                    && studio(w).session().is_some_and(|s| s.build_running())
            },
        );
    }
    p.act(4, "K3: what the install wrote", {
        let dir = dir.clone();
        move |w, r| {
            let l = lock(&dir);
            r.ok(
                l.contains("hash = \"sha256:"),
                "prism.lock pins the content hash",
            );
            let lib = fs::read_to_string(dir.join(native::GEN_DIR).join("src/lib.rs"))
                .unwrap_or_default();
            r.ok(
                lib.contains("prism_tween_extras::PrismPackagePlugin"),
                "the generated plugin adds the package's plugin",
            );
            r.ok(
                dir.join("scripts/pkg/prism_tween_extras/juice.gobo")
                    .is_file(),
                "its Gobo library is linked into the scripts",
            );
            let labels: Vec<String> = session(w)
                .timeline()
                .iter()
                .map(|e| e.label.clone())
                .collect();
            r.ok(
                labels
                    .last()
                    .is_some_and(|l| l.contains("Install prism.tween-extras")),
                format!(
                    "one History step covers Prism.toml, the lock and the crate ({:?})",
                    labels.last()
                ),
            );
        }
    });
    p.until(
        "K3: the game was rebuilt and the schema dumped again",
        900,
        {
            let dir = dir.clone();
            move |w| {
                idle_build(w)
                    && fs::read_to_string(dir.join(".prism/schema/game.json"))
                        .is_ok_and(|t| t.contains("\"Bob\"") || t.contains("::Bob"))
            }
        },
    );
    p.act(4, "K3: the build succeeded", |w, r| {
        let ok = studio(w)
            .session()
            .and_then(|s| s.build_state().finished.as_ref().map(|f| f.outcome))
            == Some(prism_studio_core::build::Outcome::Success);
        r.ok(ok, "the rebuild with the package succeeded");
    });
    p.until("K3: Bob is in Add Component, under Game", 30, |w| {
        has_bob(w)
    });
    p.act(2, "K3: reflected, so in Add Component", |w, r| {
        r.ok(
            has_bob(w),
            "Bob (the package's component) is in Add Component > Game",
        );
    });

    // ---- the script editor: completion, hover, no duplicate interface ---------------------------
    p.act(2, "K3: open a script that uses the package", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: PROBE.into(),
            line: None,
        });
    });
    p.until("K3: the editor shows it, analysed", 30, |w| {
        ed::rel(w).as_deref() == Some(PROBE) && ed::analysed(w, PROBE)
    });
    p.act(10, "K3: the module and the library resolve, with the interface written twice", |w, r| {
        let d = ed::diags(w, PROBE);
        r.ok(
            d.is_empty(),
            format!("no diagnostics: `use tweenx`, `tweenx::bob` and `use pkg::…::juice` resolve ({d:?})"),
        );
        let host = fs::read_to_string(w.resource::<Studio>().session().map(|s| s.root().join("scripts/host.goboi")).unwrap_or_default()).unwrap_or_default();
        r.ok(
            host.contains("module tweenx"),
            "the game's own scripts/host.goboi also says `module tweenx` (the package's host.goboi is the second)",
        );
        ed::focus(w);
        let at = doc_text(w, PROBE).find("tweenx::bob").map_or(0, |i| i + "tweenx::bob(e, 0.2, 0.5)".len());
        ed::set_caret(w, PROBE, at);
    });
    p.act(2, "K3: type a new call", |w, _| {
        ed::enter(w, PROBE);
        ed::type_text(w, PROBE, "tweenx::");
    });
    p.until(
        "K3: `tweenx::` completes the package's functions",
        20,
        |w| {
            ed::completion(w).is_some_and(|c| {
                ["bob", "stop_bob", "pop"]
                    .iter()
                    .all(|f| c.0.iter().any(|l| l == f))
            })
        },
    );
    p.act(2, "K3: the list has them, once each", |w, r| {
        let (labels, ..) = ed::completion(w).unwrap();
        for f in ["bob", "stop_bob", "pop"] {
            let n = labels.iter().filter(|l| *l == f).count();
            r.ok(n == 1, format!("{f} is listed once ({n})"));
        }
    });
    p.keys(&[], KeyCode::Escape, 2);
    p.act(2, "K3: put the probe back and hover", |w, _| {
        ed::set_text(w, PROBE, PROBE_TEXT);
        let at = PROBE_TEXT.find("tweenx::bob").unwrap() + 10;
        ed::hover(w, PROBE, at);
    });
    p.until("K3: hover shows the function's doc", 20, |w| {
        ed::popups(w).1.is_some()
    });
    p.act(2, "K3: the tooltip is the package's doc", |w, r| {
        let tip = ed::popups(w).1.unwrap_or_default();
        r.ok(
            tip.contains("float up and down"),
            format!("hover tells what `bob` does ({:?})", tip.lines().next()),
        );
    });

    // ---- the lock's hash covers the Rust sources -------------------------------------------------
    {
        let dir = dir.clone();
        p.act(
            4,
            "K3: a changed Rust line is a hash mismatch",
            move |_, r| {
                let reg = prism_studio_core::kind::KindRegistry::builtin();
                let cache = home_dir()
                    .map(|h| h.join("packages").join(ID))
                    .and_then(|d| fs::read_dir(d).ok()?.flatten().next().map(|e| e.path()))
                    .expect("the package's cache folder");
                let src = cache.join("crate/src/lib.rs");
                let was = fs::read_to_string(&src).unwrap();
                let mut perm = fs::metadata(&src).unwrap().permissions();
                {
                    use std::os::unix::fs::PermissionsExt;
                    perm.set_mode(perm.mode() | 0o200);
                }
                fs::set_permissions(&src, perm).unwrap();
                fs::write(&src, format!("{was}// edited\n")).unwrap();
                let report = prism_studio_core::check::check_path(&dir, &reg);
                r.ok(
                    report.problems.iter().any(|p| p.code == "packages/hash"),
                    format!(
                        "`prism check` names a changed crate file ({:?})",
                        report
                            .problems
                            .iter()
                            .map(|p| p.code.as_str())
                            .collect::<Vec<_>>()
                    ),
                );
                fs::write(&src, was).unwrap();
                let report = prism_studio_core::check::check_path(&dir, &reg);
                r.ok(
                    !report.problems.iter().any(|p| p.code == "packages/hash"),
                    "and is quiet when the file is as it was",
                );
            },
        );
    }

    // ---- Play uses it -----------------------------------------------------------------------------
    p.act(2, "K3: Play", |w, _| {
        w.write_message(StudioCommand::ShowGame);
        w.write_message(StudioCommand::Play);
    });
    p.until(
        "K3: the game runs and the world has the package's component",
        900,
        |w| {
            let Some(s) = studio(w).session() else {
                return false;
            };
            s.play().set_live_wanted(true);
            s.play().snapshot().is_some_and(|snap| {
                snap.rows
                    .iter()
                    .filter(|r| r.components.iter().any(|c| c == "Bob"))
                    .count()
                    >= 5
            })
        },
    );
    p.act(10, "K3: the gems of the menu bob", |w, r| {
        let n = session(w)
            .play()
            .snapshot()
            .map(|s| {
                s.rows
                    .iter()
                    .filter(|r| r.components.iter().any(|c| c == "Bob"))
                    .count()
            })
            .unwrap_or(0);
        r.ok(
            n >= 5,
            format!("{n} running entities have Bob (the gems of the menu)"),
        );
        let errors = session(w)
            .play()
            .console()
            .iter()
            .filter(|e| e.level == prism_slp::Level::Error)
            .map(|e| e.message.clone())
            .collect::<Vec<_>>();
        r.ok(
            errors.is_empty(),
            format!("the game logged no error ({errors:?})"),
        );
    });
    p.shot(shots, "k3_play");
    p.act(2, "K3: Stop", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.until("K3: stopped", 30, |w| {
        !session(w).play().state().is_active()
    });

    // ---- incompatible versions are refused -------------------------------------------------------
    for (n, (req, needle)) in [
        ("bevy = \"^0.19\"", "requires Bevy ^0.19"),
        ("gobo = \"^9.0\"", "requires Gobo ^9.0"),
        ("prism = \"^7.0\"", "requires Prism ^7.0"),
    ]
    .into_iter()
    .enumerate()
    {
        let (tmp, id) = (tmp.clone(), format!("t.bad{n}"));
        let (id2, id3) = (id.clone(), id.clone());
        p.act(2, &format!("K3: {id} asks for another {req}"), move |w, r| {
            let toml = format!(
                "[package]\nid = \"{id}\"\nversion = \"1.0.0\"\nname = \"bad\"\ndescription = \"x\"\nkinds = [\"runtime\"]\nrequires = {{ {req} }}\n[contents]\nrust = \"crate/\"\n"
            );
            let d = make(
                &tmp.join(format!("src-{id}")),
                &toml,
                &[
                    ("crate/Cargo.toml", &format!("[package]\nname = \"t_bad{n}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n")),
                    ("crate/src/lib.rs", "pub struct PrismPackagePlugin;\n"),
                ],
            );
            r.ok(publish(&d).is_ok(), "published");
            w.write_message(StudioCommand::Market(MarketCmd::Install { id: id2.clone(), version: None }));
        });
        p.until(&format!("K3: {id3} is refused"), 30, move |w| {
            studio(w)
                .market
                .error
                .as_deref()
                .is_some_and(|e| e.contains(needle))
        });
        p.act(2, "K3: the error names both versions", move |w, r| {
            let e = studio(w).market.error.clone().unwrap_or_default();
            r.ok(
                e.contains("this "),
                format!("it says what the project has ({e})"),
            );
            r.ok(
                studio(w).market.confirm.is_none(),
                "no question: nothing was installed",
            );
        });
    }

    // ---- remove reverts cleanly; Undo brings it back ----------------------------------------------
    p.act(2, "K3: remove the package", |w, _| {
        w.write_message(StudioCommand::Market(MarketCmd::Remove(ID.into())));
    });
    {
        let dir = dir.clone();
        p.until(
            "K3: removed: the lock, the crate and the link are as before",
            60,
            move |_| {
                !lock(&dir).contains(ID)
                    && !gen_cargo(&dir).contains("prism_tween_extras")
                    && !dir.join("scripts/pkg/prism_tween_extras").exists()
            },
        );
    }
    p.act(4, "K3: Prism.toml and the generated crate", {
        let dir = dir.clone();
        move |_, r| {
            let toml = fs::read_to_string(dir.join("Prism.toml")).unwrap_or_default();
            r.ok(!toml.contains(ID), "Prism.toml no longer names it");
            let lib = fs::read_to_string(dir.join(native::GEN_DIR).join("src/lib.rs"))
                .unwrap_or_default();
            r.ok(
                lib.contains("pub struct PrismPackagesPlugin")
                    && !lib.contains("prism_tween_extras"),
                "the generated crate is the empty one (the game still builds)",
            );
        }
    });
    p.until("K3: the rebuild without it ended", 900, |w| idle_build(w));
    p.until("K3: Bob is gone from Add Component", 60, |w| !has_bob(w));
    p.act(2, "K3: Undo", |w, _| {
        w.write_message(StudioCommand::History(
            crate::history_ui::HistoryCmd::UndoProject,
        ));
    });
    {
        let dir = dir.clone();
        p.until(
            "K3: Undo brought the package, the lock and the crate back",
            60,
            move |_| lock(&dir).contains(ID) && gen_cargo(&dir).contains("prism_tween_extras"),
        );
    }
    p.until("K3: the rebuild after Undo ended", 900, |w| idle_build(w));
    p.act(4, "K3: done", |_, _| {});
}
