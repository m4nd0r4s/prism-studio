//! The scripted check of **the Problems panel** (UX1c, B3), on a copy of Volley.
//!
//! Three real problems are seeded, one of each kind the panel was made for, and the panel is
//! driven with a real pointer:
//!
//! * a **script error**: a `.gobo` file written into the project with an unknown name;
//! * a **shader error** (and a warning): an entry in Prism's error log, the way its pipeline
//!   reports one, naming `materials/shard.wesl` at a line;
//! * a **broken scene reference**: an instance of a prefab whose file is then deleted.
//!
//! What is checked: each is listed with its severity icon, its source, its message and its
//! `file:line`; the counts on the tab, the chips, the summary and the status bar agree; Prism's own
//! status counter is hidden; the filters (severity chips, source menu, text) narrow the list and
//! bring it back; a click on a row goes to the place (the script at its line, the shader file, the
//! entity); fixing a problem makes its row leave (the script rewritten, the log cleared, the
//! instance undone); with nothing left the empty state says so.
//!
//! `PRISM_STUDIO_CHECK_ONLY=problems` runs it alone; `PRISM_STUDIO_SHOTS=<dir>` keeps pictures.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::ui::ComputedNode;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::{HostStatus, ShellAction, ShellButton};
use bevy_prism::inspector_core::{ErrorEntry, ErrorLog, ErrorSeverity, ErrorSource};

use super::layout2::{Finder, click, finder, named, settle};
use super::vpbar::resize;
use super::*;
use crate::problems_ui::{Problems, ProblemsBadge, Sevr, Source};
use crate::scene_model::SceneCmd;
use crate::tabs::StripTab;

const SEED: &str = "scripts/problems_seed.gobo";
const BAD: &str = "// the Problems check breaks this on purpose\nfn seeded() -> int {\n    let total = 1 + not_a_name\n    total\n}\n";
const GOOD: &str = "// the Problems check mended it\nfn seeded() -> int {\n    1\n}\n";
const SHADER: &str = "assets/materials/shard.wesl";
const PREFAB_SRC: &str = "assets/prefabs/bullet.prefab.ron";
const PREFAB_TMP: &str = "assets/prefabs/problems_tmp.prefab.ron";
const PREFAB_OF: &str = "prefabs/problems_tmp.prefab.ron";

fn probs(w: &World) -> &Problems {
    w.resource::<Problems>()
}

fn texts_under(w: &World, e: Entity, out: &mut Vec<String>) {
    if let Some(t) = w.get::<Text>(e) {
        out.push(t.0.clone());
    }
    if let Some(c) = w.get::<Children>(e) {
        for k in c.iter() {
            texts_under(w, k, out);
        }
    }
}

/// The rows on screen with the texts in them.
fn rows(w: &mut World) -> Vec<(Entity, Vec<String>)> {
    let es: Vec<Entity> = w
        .query::<(Entity, &Name, &ComputedNode)>()
        .iter(w)
        .filter(|(_, n, c)| n.as_str() == "studio.problems.row" && c.size.x > 0.0)
        .map(|(e, ..)| e)
        .collect();
    es.into_iter()
        .map(|e| {
            let mut v = Vec::new();
            texts_under(w, e, &mut v);
            (e, v)
        })
        .collect()
}

fn row_with(needle: &'static str) -> Finder {
    Arc::new(move |w| {
        rows(w)
            .into_iter()
            .find(|(_, t)| t.iter().any(|s| s.contains(needle)))
            .map(|(e, _)| e)
    })
}

fn row_texts(w: &mut World, needle: &str) -> Option<Vec<String>> {
    rows(w)
        .into_iter()
        .find(|(_, t)| t.iter().any(|s| s.contains(needle)))
        .map(|(_, t)| t)
}

fn named_texts(w: &mut World, id: &str) -> Vec<String> {
    let Some(e) = named(w, id) else {
        return Vec::new();
    };
    let mut v = Vec::new();
    texts_under(w, e, &mut v);
    v
}

fn summary(w: &mut World) -> String {
    named_texts(w, "studio.problems.summary")
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn badge(w: &mut World) -> (bool, String) {
    let es: Vec<Entity> = w
        .query_filtered::<Entity, With<ProblemsBadge>>()
        .iter(w)
        .collect();
    let Some(&e) = es.first() else {
        return (false, String::new());
    };
    let mut v = Vec::new();
    texts_under(w, e, &mut v);
    let shown = w.get::<Node>(e).is_some_and(|n| n.display != Display::None)
        && w.get::<ComputedNode>(e).is_some_and(|c| c.size.x > 0.0);
    (shown, v.join(""))
}

fn status_text(w: &World) -> Option<String> {
    w.resource::<HostStatus>()
        .get("studio.problems")
        .map(|i| i.text().to_string())
}

fn prism_counter_hidden(w: &mut World) -> bool {
    let mut q = w.query::<(&ShellButton, &Node)>();
    let hit: Vec<bool> = q
        .iter(w)
        .filter(|(b, _)| b.0 == ShellAction::Problems)
        .map(|(_, n)| n.display == Display::None)
        .collect();
    !hit.is_empty() && hit.iter().all(|h| *h)
}

fn tab_problems() -> Finder {
    Arc::new(|w| {
        let mut q = w.query::<(Entity, &StripTab, &ComputedNode)>();
        q.iter(w)
            .find(|(_, t, c)| t.title == "Problems" && c.size.x > 0.0)
            .map(|(e, ..)| e)
    })
}

fn list_on_screen(w: &mut World) -> bool {
    named(w, "studio.problems.list").is_some()
}

fn root_of(w: &World) -> PathBuf {
    studio(w)
        .session()
        .map(|s| s.root().to_path_buf())
        .unwrap_or_default()
}

fn active_doc(w: &World) -> Option<String> {
    studio(w)
        .session()
        .and_then(|s| s.docs().active().map(str::to_string))
}

fn caret_line(w: &mut World, rel: &str) -> Option<usize> {
    let at = crate::code::caret(w, rel)?;
    let text = doc_text(w, rel);
    Some(prism_studio_core::script::line_col(&text, at).0)
}

fn has_item(w: &World, f: impl Fn(&crate::problems_ui::Item) -> bool) -> bool {
    probs(w).items.iter().any(f)
}

fn set_filter_text(w: &mut World, text: &str) {
    let field = named(w, "studio.problems.search");
    let input = field.and_then(|f| {
        w.get::<bevy_prism::inspector::widgets::kit::SearchField>(f)
            .map(|s| s.input)
    });
    if let Some(i) = input
        && let Some(mut e) = w.get_mut::<bevy::text::EditableText>(i)
    {
        e.editor_mut().set_text(text);
    }
}

fn shader_entry(message: &str, line: u32) -> ErrorEntry {
    ErrorEntry {
        source: ErrorSource::Shader,
        owner: "shader materials/shard.wesl".into(),
        message: message.into(),
        detail: format!("error: {message}\n --> materials/shard.wesl:{line}:5"),
        file: Some("materials/shard.wesl".into()),
        line: Some(line),
        column: Some(5),
        count: 1,
        first_frame: 1,
        last_frame: 1,
        quarantined: false,
    }
}

#[derive(Resource, Clone, Copy)]
struct Base(usize, usize);

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    p.act(0, "close the fixture project", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(root.to_path_buf());
    super::i3::open_volley(p, &tmp);
    resize(p, "problems", 1728.0, 985.0, false);
    p.act(6, "UX1c: the default layout", |w, _| {
        super::layout2::cmd(w, crate::dock::DockCmd::Reset);
    });
    settle(p, 40);
    // the tab is where the dock puts it: a real click opens the panel
    click(p, "the Problems tab", tab_problems());
    p.until("UX1c: the Problems panel shows", 30, list_on_screen);
    settle(p, 20);

    // ---- before: the project's own state, and the old places are gone --------------------------------
    p.act(4, "UX1c: the panel, before anything is seeded", |w, r| {
        let (e, wn) = probs(w).totals();
        w.insert_resource(Base(e, wn));
        for i in probs(w).items.iter().filter(|i| i.severity == Sevr::Error) {
            eprintln!(
                "  before the seeds: {:?} {:?} {}",
                i.source, i.file, i.message
            );
        }
        r.ok(
            named(w, "studio.problems.search").is_some(),
            "the search field is there",
        );
        for id in [
            "studio.problems.errors",
            "studio.problems.warnings",
            "studio.problems.source",
            "studio.problems.by_file",
            "studio.problems.clear",
        ] {
            r.ok(named(w, id).is_some(), format!("{id} is on the toolbar"));
        }
        r.ok(
            prism_counter_hidden(w),
            "Prism's own counter in the status bar is hidden",
        );
        r.ok(
            status_text(w).is_some(),
            "the Studio's counter is in the status bar",
        );
        let tools = crate::pages::builtin_tools();
        r.ok(
            tools.iter().all(|t| t.id != "prism.Errors"),
            "the Window menu and the palette no longer offer a Prism Errors tool",
        );
        r.ok(
            !prism_studio_core::dock::tool_is_bottom("prism.Errors"),
            "prism.Errors is not a bottom tool any more",
        );
        r.ok(
            crate::dock::page_of("studio.problems").is_some(),
            "studio.problems is a real panel (no stub)",
        );
    });

    // ---- seed: a script error ---------------------------------------------------------------------
    p.act(2, "UX1c: seed a script error", |w, _| {
        let root = root_of(w);
        let _ = fs::create_dir_all(root.join("scripts"));
        fs::write(root.join(SEED), BAD).expect("seed script");
    });
    p.until("UX1c: the script error is listed", 90, |w| {
        has_item(w, |i| {
            i.source == Source::Script
                && i.file.as_deref() == Some(SEED)
                && i.severity == Sevr::Error
        })
    });

    // ---- seed: a shader error and a warning, as Prism's log carries them -------------------------
    p.act(2, "UX1c: seed a shader error and a warning", |w, _| {
        let mut log = w.resource_mut::<ErrorLog>();
        log.push(shader_entry("unknown identifier `spectrum2`", 6));
        log.push_with(
            shader_entry("`tint` is never used", 11),
            ErrorSeverity::Warning,
        );
    });
    p.until("UX1c: the shader problems are listed", 40, |w| {
        has_item(w, |i| {
            i.source == Source::Shader && i.severity == Sevr::Error
        }) && has_item(w, |i| {
            i.source == Source::Shader && i.severity == Sevr::Warning
        })
    });

    // ---- seed: a broken scene reference ---------------------------------------------------------------
    p.act(2, "UX1c: a prefab to instantiate", |w, _| {
        let root = root_of(w);
        fs::copy(root.join(PREFAB_SRC), root.join(PREFAB_TMP)).expect("prefab copy");
    });
    settle(p, 60);
    p.act(4, "UX1c: instantiate it", |w, _| {
        w.write_message(StudioCommand::Scene(SceneCmd::Instantiate {
            of: PREFAB_OF.into(),
            parent: None,
            at: None,
        }));
    });
    settle(p, 20);
    p.act(2, "UX1c: delete the prefab's file", |w, _| {
        let root = root_of(w);
        fs::remove_file(root.join(PREFAB_TMP)).expect("remove prefab");
    });
    p.until("UX1c: the scene says it is broken", 90, |w| {
        has_item(w, |i| {
            i.source == Source::Scene && i.severity == Sevr::Error
        })
    });
    settle(p, 40);

    // Prism's error toasts sit over the dock's left until they are dismissed (the hand does it
    // with their X); the scripted pointer needs the toolbar clear
    p.act(4, "UX1c: dismiss the toasts", |w, _| {
        w.resource_scope(
            |w: &mut World, mut t: Mut<bevy_prism::inspector::widgets::kit::toast::Toasts>| {
                let mut c = w.commands();
                t.clear(&mut c);
            },
        );
    });
    p.until("UX1c: the toasts are gone", 30, |w| {
        let mut q = w.query::<(&Name, &ComputedNode)>();
        !q.iter(w)
            .any(|(n, c)| n.as_str() == "toast" && c.size.x > 0.0)
    });

    // ---- what is listed -----------------------------------------------------------------------------
    p.act(6, "UX1c: every seeded problem is a row", |w, r| {
        let Base(be, bw) = *w.resource::<Base>();
        let (e, wn) = probs(w).totals();
        r.ok(
            e == be + 3 && wn == bw + 1,
            format!("three errors and a warning were added ({be}/{bw} -> {e}/{wn})"),
        );
        if e != be + 3 || wn != bw + 1 {
            for i in &probs(w).items {
                eprintln!(
                    "  listed: {:?} {:?} {:?} {}",
                    i.severity, i.source, i.file, i.message
                );
            }
        }
        let err_glyph = Icon::Error.glyph().to_string();
        let warn_glyph = Icon::Warning.glyph().to_string();
        match row_texts(w, "not_a_name").or_else(|| row_texts(w, "unknown")) {
            Some(t) => {
                r.ok(
                    t.first() == Some(&err_glyph),
                    format!("the script row has the error icon ({t:?})"),
                );
                r.ok(
                    t.iter().any(|s| s == "script"),
                    "it says its source: script",
                );
                r.ok(
                    t.iter().any(|s| s.starts_with("line 3")),
                    "it has its line under the file header (line 3)",
                );
            }
            None => r.ok(false, "the script error has a row"),
        }
        r.ok(
            !named_texts(w, &format!("file {SEED}")).is_empty()
                || has_item(w, |i| i.file.as_deref() == Some(SEED)),
            "the file has its header",
        );
        match row_texts(w, "spectrum2") {
            Some(t) => {
                r.ok(
                    t.first() == Some(&err_glyph),
                    "the shader error has the error icon",
                );
                r.ok(t.iter().any(|s| s == "shader"), "source: shader");
                r.ok(
                    t.iter().any(|s| s == "line 6:5"),
                    format!("its place is line 6:5 ({t:?})"),
                );
            }
            None => r.ok(false, "the shader error has a row"),
        }
        match row_texts(w, "never used") {
            Some(t) => r.ok(
                t.first() == Some(&warn_glyph),
                "the shader warning has the warning icon",
            ),
            None => r.ok(false, "the shader warning has a row"),
        }
        r.ok(
            probs(w).items.iter().any(|i| {
                i.source == Source::Scene
                    && i.entity.is_some()
                    && i.message.contains("problems_tmp")
            }),
            "the broken reference names its entity and the missing prefab",
        );
    });
    p.act(4, "UX1c: the counts agree", |w, r| {
        let (e, wn) = probs(w).totals();
        let total = e + wn;
        let (shown, text) = badge(w);
        r.ok(
            shown && text == total.to_string(),
            format!("the tab says {total} ({text:?})"),
        );
        let s = summary(w);
        r.ok(
            s.starts_with(&format!("{e} error")) && s.contains(&format!("{wn} warning")),
            format!("the summary says {e} errors, {wn} warnings ({s:?})"),
        );
        let chips = (
            named_texts(w, "studio.problems.errors"),
            named_texts(w, "studio.problems.warnings"),
        );
        r.ok(
            chips.0.iter().any(|t| *t == format!("Errors {e}"))
                && chips.1.iter().any(|t| *t == format!("Warnings {wn}")),
            format!("the chips count them ({chips:?})"),
        );
        let st = status_text(w).unwrap_or_default();
        r.ok(
            st == format!("{e} · {wn}"),
            format!("the status bar says {e} · {wn} ({st:?})"),
        );
        r.ok(
            w.resource::<HostStatus>()
                .get("studio.problems")
                .is_some_and(|i| i.tone_of() == bevy_prism::inspector::shell::StatusTone::Error),
            "and wears the error tone",
        );
    });
    p.shot(shots, "ux1c_problems_1728");

    // ---- the filters, with a real pointer ---------------------------------------------------------------
    click(
        p,
        "the Errors chip (hide errors)",
        finder("studio.problems.errors"),
    );
    settle(p, 20);
    p.act(4, "UX1c: warnings only", |w, r| {
        let Base(_, bw) = *w.resource::<Base>();
        let n = rows(w).len();
        r.ok(!probs(w).show_errors, "the Errors chip is off");
        r.ok(
            n == bw + 1 && summary(w).starts_with("0 errors"),
            format!("only the warnings are listed ({n} rows, {:?})", summary(w)),
        );
        r.ok(
            summary(w).contains("shown"),
            "the summary says how many of how many are shown",
        );
    });
    click(
        p,
        "the Errors chip (show errors)",
        finder("studio.problems.errors"),
    );
    settle(p, 20);
    p.act(4, "UX1c: the errors are back", |w, r| {
        let (e, wn) = probs(w).totals();
        r.ok(
            probs(w).show_errors && rows(w).len() == e + wn,
            format!("every problem is a row again ({})", rows(w).len()),
        );
    });
    // the source menu
    click(p, "the Source button", finder("studio.problems.source"));
    p.until("UX1c: the Source menu is open", 20, |w| {
        super::layout2::open_menus(w) == 1
    });
    p.act(
        2,
        "UX1c: the menu lists the sources that have problems",
        |w, r| {
            for id in ["src:all", "src:script", "src:shader", "src:scene"] {
                r.ok(
                    named(w, &format!("menu.{id}")).is_some(),
                    format!("{id} is a row"),
                );
            }
            r.ok(
                named(w, "menu.src:GPU").is_none(),
                "a source with nothing is not offered",
            );
        },
    );
    click(
        p,
        "the shader source",
        Arc::new(|w| named(w, "menu.src:shader")),
    );
    settle(p, 20);
    p.act(4, "UX1c: only the shader's problems", |w, r| {
        let n = rows(w).len();
        r.ok(
            probs(w).source == Some(Source::Shader) && n == 2,
            format!("two shader rows ({n})"),
        );
        let label = named_texts(w, "studio.problems.source");
        r.ok(
            label.iter().any(|t| t == "shader"),
            format!("the button says what it filters ({label:?})"),
        );
    });
    click(
        p,
        "the Source button again",
        finder("studio.problems.source"),
    );
    p.until("UX1c: the Source menu is open again", 20, |w| {
        super::layout2::open_menus(w) == 1
    });
    click(p, "all sources", Arc::new(|w| named(w, "menu.src:all")));
    settle(p, 20);
    // the text filter
    p.act(2, "UX1c: type in the filter", |w, _| {
        set_filter_text(w, "spectrum2");
    });
    settle(p, 20);
    p.act(4, "UX1c: the text narrows the list", |w, r| {
        let n = rows(w).len();
        r.ok(
            n == 1 && probs(w).search == "spectrum2",
            format!("one row matches 'spectrum2' ({n}, {:?})", probs(w).search),
        );
        set_filter_text(w, "zzzz-nothing");
    });
    settle(p, 20);
    p.act(4, "UX1c: a filter that matches nothing says so", |w, r| {
        r.ok(
            named(w, "studio.problems.nomatch").is_some(),
            "the 'Nothing matches' state shows",
        );
        set_filter_text(w, "");
    });
    settle(p, 20);
    // grouping off: one flat list with the file in every row
    click(p, "the By file chip", finder("studio.problems.by_file"));
    settle(p, 20);
    p.act(4, "UX1c: a flat list shows the whole place", |w, r| {
        r.ok(!probs(w).by_file, "grouping is off");
        r.ok(
            named(w, "studio.problems.file").is_none(),
            "no file headers",
        );
        let t = row_texts(w, "spectrum2").unwrap_or_default();
        r.ok(
            t.iter().any(|s| s.contains("materials/shard.wesl:6:5")),
            format!("the row says file:line:col ({t:?})"),
        );
    });
    click(
        p,
        "the By file chip again",
        finder("studio.problems.by_file"),
    );
    settle(p, 20);

    // ---- a click goes to the place --------------------------------------------------------------------
    click(p, "the script's row", row_with("not_a_name"));
    p.until("UX1c: the script is open at its line", 60, |w| {
        active_doc(w).as_deref() == Some(SEED)
    });
    settle(p, 20);
    p.act(4, "UX1c: the caret is on the error's line", |w, r| {
        let l = caret_line(w, SEED);
        r.ok(l == Some(3), format!("the caret is on line 3 ({l:?})"));
        r.ok(
            named(w, "studio.problems.card").is_some(),
            "the row opened its card",
        );
        let card = named_texts(w, "studio.problems.card");
        r.ok(
            card.iter().any(|t| t.contains("not_a_name")),
            "the card has the whole diagnostic",
        );
        for id in [
            "studio.problems.open",
            "studio.problems.external",
            "studio.problems.copy",
        ] {
            r.ok(named(w, id).is_some(), format!("{id} is on the card"));
        }
    });
    // (the dock is short: the filter brings the row into view, as it would for a hand)
    p.act(2, "UX1c: filter to the shader's row", |w, _| {
        set_filter_text(w, "spectrum2");
    });
    settle(p, 20);
    click(p, "the shader's row", row_with("spectrum2"));
    p.until("UX1c: the shader is open", 60, |w| {
        active_doc(w).as_deref() == Some(SHADER)
    });
    settle(p, 20);
    p.act(4, "UX1c: the shader opened at line 6", |w, r| {
        let l = caret_line(w, SHADER);
        r.ok(l == Some(6), format!("the caret is on line 6 ({l:?})"));
    });
    // the scene's row selects the entity (the scene tab is where it is)
    p.act(2, "UX1c: back to the scene", |w, _| {
        w.write_message(StudioCommand::ActivateDocument(
            "assets/levels/arena.scene.ron".into(),
        ));
        w.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: "camera".into(),
            extend: false,
            range: false,
        }));
    });
    settle(p, 20);
    p.act(2, "UX1c: filter to the scene problem", |w, _| {
        set_filter_text(w, "problems_tmp");
    });
    settle(p, 20);
    click(p, "the scene problem's row", row_with("problems_tmp"));
    settle(p, 20);
    p.act(4, "UX1c: the instance is selected", |w, r| {
        let want = probs(w)
            .items
            .iter()
            .find(|i| i.source == Source::Scene && i.message.contains("problems_tmp"))
            .and_then(|i| i.entity.clone());
        let sel = studio(w).scene.selection.clone();
        r.ok(
            want.is_some() && sel == want.into_iter().collect::<Vec<_>>(),
            format!("the broken instance is the selection ({sel:?})"),
        );
    });
    p.shot(shots, "ux1c_problems_card_1728");

    p.act(2, "UX1c: the filter is cleared", |w, _| {
        set_filter_text(w, "");
    });
    settle(p, 20);

    // ---- fixing clears --------------------------------------------------------------------------------
    p.act(2, "UX1c: mend the script", |w, _| {
        let root = root_of(w);
        fs::write(root.join(SEED), GOOD).expect("mend");
    });
    p.until("UX1c: the script's row is gone", 90, |w| {
        !has_item(w, |i| {
            i.source == Source::Script && i.file.as_deref() == Some(SEED)
        })
    });
    click(p, "Clear", finder("studio.problems.clear"));
    p.until("UX1c: the log's rows are gone", 30, |w| {
        !has_item(w, |i| i.source == Source::Shader && i.log.is_some())
    });
    p.act(2, "UX1c: undo the instance", |w, _| {
        w.write_message(StudioCommand::Undo);
    });
    p.until("UX1c: the scene's problem is gone", 60, |w| {
        !has_item(w, |i| {
            i.source == Source::Scene && i.message.contains("problems_tmp")
        })
    });
    settle(p, 40);
    p.act(4, "UX1c: the counters went back", |w, r| {
        let Base(be, bw) = *w.resource::<Base>();
        let (e, wn) = probs(w).totals();
        // (the mended seed script and the shader opened by a click are open documents now: they
        // may have a diagnostic of their own)
        let seed = probs(w)
            .items
            .iter()
            .filter(|i| i.file.as_deref() == Some(SEED) || i.file.as_deref() == Some(SHADER))
            .collect::<Vec<_>>();
        let (e, wn) = (
            e - seed.iter().filter(|i| i.severity == Sevr::Error).count(),
            wn - seed.iter().filter(|i| i.severity == Sevr::Warning).count(),
        );
        r.ok(
            (e, wn) == (be, bw),
            format!(
                "back to the project's own state ({e}/{wn} vs {be}/{bw}; left: {:?})",
                probs(w)
                    .items
                    .iter()
                    .map(|i| (
                        i.source.label(),
                        i.severity,
                        i.message.clone(),
                        i.file.clone()
                    ))
                    .collect::<Vec<_>>()
            ),
        );
        let (shown, text) = badge(w);
        let (te, tw) = probs(w).totals();
        r.ok(
            shown == (te + tw > 0) && (te + tw == 0 || text == (te + tw).to_string()),
            format!("the tab says {text:?}"),
        );
        if te + tw == 0 {
            r.ok(
                named(w, "studio.problems.empty").is_some(),
                "nothing left: the empty state says so",
            );
            r.ok(
                status_text(w).as_deref() == Some("0"),
                "the status bar says 0",
            );
        }
    });
    p.shot(shots, "ux1c_problems_after_1728");

    // ---- the narrow window ----------------------------------------------------------------------------
    p.act(2, "UX1c: seed again for the picture", |w, _| {
        let root = root_of(w);
        fs::write(root.join(SEED), BAD).expect("seed");
        w.resource_mut::<ErrorLog>()
            .push(shader_entry("unknown identifier `spectrum2`", 6));
    });
    p.until("UX1c: both are listed", 90, |w| {
        has_item(w, |i| i.source == Source::Script) && has_item(w, |i| i.source == Source::Shader)
    });
    resize(p, "problems", 864.0, 700.0, false);
    settle(p, 40);
    p.act(4, "UX1c: dismiss the toasts for the picture", |w, _| {
        w.resource_scope(
            |w: &mut World, mut t: Mut<bevy_prism::inspector::widgets::kit::toast::Toasts>| {
                let mut c = w.commands();
                t.clear(&mut c);
            },
        );
    });
    settle(p, 30);
    p.act(4, "UX1c: at 864 wide", |w, r| {
        r.ok(list_on_screen(w), "the panel is on screen");
        let n = rows(w).len();
        r.ok(n >= 2, format!("its rows are there ({n})"));
    });
    p.shot(shots, "ux1c_problems_864");
}
