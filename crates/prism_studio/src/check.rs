//! The scripted check (`PRISM_STUDIO_CHECK=1`), in the style of Prism's `PRISM_INSPECTOR_CHECK`.
//!
//! The real binary, in a real window, driven by real key messages and the palette's own input:
//!
//! 1. starts at the **hub** with two recent projects (one of them gone);
//! 2. opens a fixture project (a tiny Cargo crate with a `Prism.toml`, an asset and a type error);
//! 3. opens **each Studio page by the palette and by its shortcut**;
//! 4. runs a **build that fails**, finds the error with its file and line on the Build page and
//!    opens it from there; fixes the file in its document, saves it, and builds again, which
//!    succeeds;
//! 5. opens a `.mat.ron`, drags a value (one undo step), saves, undoes, redoes (**one line of the
//!    file changes, the comment stays**);
//! 6. an **external change** to a clean document reloads it, to a dirty one asks (keep mine);
//! 7. closing a dirty document asks (cancel, then don't save);
//! 8. what the Studio creates through `OwnedAssets` is not listed by the Materials model;
//! 9. closes the project (back to the hub) and exits 0, or prints what failed and exits 1.
//!
//! `PRISM_STUDIO_SHOTS=<folder>` saves the pictures of the report (`hub.png`,
//! `shell_build_failed.png`, `document_dirty.png`, …). Nothing outside a temporary directory is
//! touched: the fixture, the recents, the shell's layout file and Cargo's `target/` all live there.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyCode, KeyboardInput, NativeKey};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::text::EditableText;
use bevy::window::PrimaryWindow;
use bevy::winit::WinitSettings;
use bevy_prism::inspector::shell::PageRegistry;
use bevy_prism::inspector::shell::commands::CommandRegistry;
use bevy_prism::inspector::shell::palette::PaletteState;
use bevy_prism::inspector::widgets::kit::NumberField;
use bevy_prism::inspector::{InspectorUi, InspectorUiCommand, Panel};
use prism_doc::Path as DocPath;
use prism_studio_core::build::Outcome;
use prism_studio_core::config::Recents;
use prism_studio_core::document::External;

use crate::Options;
use crate::commands::StudioCommand;
use crate::model::{Answer, Prompt, Studio};
use crate::ownership::OwnedAssets;
use crate::pages;
use crate::ui::Clickable;
use crate::workspace::DocField;

const MAT: &str = "assets/materials/rock.mat.ron";
const ROCK: &str = "// A rock for the check.\n(\n    type: \"rock\",\n    params: (\n        moss_amount: 0.6,   // wet\n        uv_scale: (3.0, 2.0),\n    ),\n    textures: ( moss: \"textures/moss.png\" ),\n)\n";
const BROKEN: &str =
    "fn main() {\n    let answer: i32 = \"forty-two\";\n    println!(\"{answer}\");\n}\n";
const FIXED: &str = "fn main() {\n    let answer: i32 = 42;\n    println!(\"{answer}\");\n}\n";

/// The scripted check.
pub struct Check {
    root: PathBuf,
    shots: Option<PathBuf>,
}

impl Check {
    /// `Some` when `PRISM_STUDIO_CHECK` is set: makes the fixture and points the Studio at a
    /// temporary configuration directory.
    pub fn from_env(options: &mut Options) -> Option<Check> {
        std::env::var_os("PRISM_STUDIO_CHECK")?;
        let tmp = std::env::temp_dir().join(format!("prism_studio_check_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let root = tmp.join("demo");
        fs::create_dir_all(root.join("src")).expect("the fixture's directory");
        fs::create_dir_all(root.join("assets/materials")).expect("the fixture's directory");
        let write =
            |rel: &str, text: &str| fs::write(root.join(rel), text).expect("a fixture file");
        write(
            "Prism.toml",
            "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
        );
        write(
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
        );
        write("src/main.rs", BROKEN);
        write(MAT, ROCK);
        write(
            "assets/notes.md",
            "# Notes\nThe demo project of the scripted check.\n",
        );
        // Per-user state in the temporary directory, with two recent projects.
        let config = tmp.join("config");
        let mut recents = Recents::default();
        recents.touch(
            Path::new("/nonexistent/halflight"),
            "halflight",
            prism_studio_core::config::now() - 86_400 * 3,
        );
        recents.touch(&root, "demo", prism_studio_core::config::now() - 600);
        recents.save(&config).expect("the recents");
        options.config_dir = Some(config.clone());
        options.project = None;
        // SAFETY: called first thing in `main`, before Bevy starts any thread.
        unsafe {
            std::env::set_var("CARGO_TARGET_DIR", tmp.join("target"));
            std::env::set_var(
                bevy_prism::inspector::theme::PREFS_ENV,
                config.join("ui.ron"),
            );
        }
        Some(Check {
            root,
            shots: std::env::var_os("PRISM_STUDIO_SHOTS").map(PathBuf::from),
        })
    }

    /// Adds the check's program to the app. The loop runs every frame while it does.
    pub fn install(self, app: &mut App) {
        let program = program(&self.root, self.shots.clone());
        app.insert_resource(WinitSettings::game())
            .insert_resource(Runner {
                steps: program,
                at: 0,
                waited: 0,
                since: Instant::now(),
                report: Report::default(),
                root: self.root,
            })
            .add_systems(Last, run);
    }
}

// ---- the runner -------------------------------------------------------------------------------

#[derive(Default)]
struct Report {
    notes: Vec<String>,
    failures: Vec<String>,
}

impl Report {
    fn ok(&mut self, cond: bool, what: impl Into<String>) {
        if cond {
            self.notes.push(what.into());
        } else {
            self.failures.push(what.into());
        }
    }
}

type Act = Box<dyn FnMut(&mut World, &mut Report) + Send + Sync>;
type Cond = Box<dyn FnMut(&mut World) -> bool + Send + Sync>;

enum Step {
    /// Wait `gap` frames, then do it.
    Act(u32, String, Act),
    /// Poll every frame until the condition holds; fail the check after the timeout.
    Wait(String, Duration, Cond),
}

#[derive(Resource)]
struct Runner {
    steps: Vec<Step>,
    at: usize,
    waited: u32,
    since: Instant,
    report: Report,
    root: PathBuf,
}

fn run(world: &mut World) {
    let Some(mut r) = world.remove_resource::<Runner>() else {
        return;
    };
    if r.at < r.steps.len() {
        // One step at a time; a step is taken out so it can borrow the world.
        let mut step = std::mem::replace(
            &mut r.steps[r.at],
            Step::Act(0, String::new(), Box::new(|_, _| {})),
        );
        let done = match &mut step {
            Step::Act(gap, name, f) => {
                if r.waited < *gap {
                    r.waited += 1;
                    false
                } else {
                    let _ = name;
                    f(world, &mut r.report);
                    true
                }
            }
            Step::Wait(name, timeout, cond) => {
                if cond(world) {
                    true
                } else if r.since.elapsed() > *timeout {
                    let msg = format!("timed out waiting for: {name}");
                    r.report.failures.push(msg);
                    r.at = r.steps.len(); // stop
                    false
                } else {
                    false
                }
            }
        };
        if r.at < r.steps.len() {
            r.steps[r.at] = step;
        }
        if done {
            r.at += 1;
            r.waited = 0;
            r.since = Instant::now();
        }
    }
    if r.at >= r.steps.len() {
        let pass = r.report.failures.is_empty();
        for n in &r.report.notes {
            println!("PRISM_STUDIO_CHECK ok: {n}");
        }
        for f in &r.report.failures {
            eprintln!("PRISM_STUDIO_CHECK FAIL: {f}");
        }
        println!(
            "PRISM_STUDIO_CHECK: {} ({} checks, {} failed)",
            if pass { "PASS" } else { "FAIL" },
            r.report.notes.len() + r.report.failures.len(),
            r.report.failures.len()
        );
        let _ = fs::remove_dir_all(r.root.parent().unwrap_or(&r.root));
        world.write_message(if pass {
            AppExit::Success
        } else {
            AppExit::error()
        });
        return; // the resource is dropped
    }
    world.insert_resource(r);
}

// ---- helpers for the program ------------------------------------------------------------------

fn studio(w: &World) -> &Studio {
    w.resource::<Studio>()
}

fn session(w: &World) -> &prism_studio_core::session::Session {
    studio(w).session().expect("a project is open")
}

fn doc_text(w: &World, rel: &str) -> String {
    session(w)
        .docs()
        .get(rel)
        .map(|d| d.text().to_string())
        .unwrap_or_default()
}

fn window(w: &mut World) -> Entity {
    w.query_filtered::<Entity, With<PrimaryWindow>>()
        .single(w)
        .unwrap_or(Entity::PLACEHOLDER)
}

/// The logical key and the text a physical key makes (what text inputs read).
fn logical(code: KeyCode) -> (Key, Option<String>) {
    let name = format!("{code:?}");
    match code {
        KeyCode::ControlLeft | KeyCode::ControlRight => (Key::Control, None),
        KeyCode::ShiftLeft | KeyCode::ShiftRight => (Key::Shift, None),
        KeyCode::SuperLeft | KeyCode::SuperRight => (Key::Super, None),
        KeyCode::AltLeft | KeyCode::AltRight => (Key::Alt, None),
        KeyCode::Escape => (Key::Escape, None),
        KeyCode::Enter => (Key::Enter, None),
        _ if name.starts_with("Key") && name.len() == 4 => {
            let c = name[3..].to_lowercase();
            (Key::Character(c.clone().into()), Some(c))
        }
        _ if name.starts_with("Digit") && name.len() == 6 => {
            let c = name[5..].to_string();
            (Key::Character(c.clone().into()), Some(c))
        }
        _ => (Key::Unidentified(NativeKey::Unidentified), None),
    }
}

fn key_event(w: &mut World, code: KeyCode, state: ButtonState) {
    let window = window(w);
    let (logical_key, text) = logical(code);
    w.write_message(KeyboardInput {
        key_code: code,
        logical_key,
        state,
        text: if state == ButtonState::Pressed {
            text.map(Into::into)
        } else {
            None
        },
        repeat: false,
        window,
    });
}

/// Presses the modifiers and the key together, or releases them in the reverse order.
fn chord(w: &mut World, mods: &[KeyCode], key: KeyCode, press: bool) {
    let state = if press {
        ButtonState::Pressed
    } else {
        ButtonState::Released
    };
    if press {
        for m in mods {
            key_event(w, *m, state);
        }
        key_event(w, key, state);
    } else {
        key_event(w, key, state);
        for m in mods.iter().rev() {
            key_event(w, *m, state);
        }
    }
}

/// `Cmd` on a Mac, `Ctrl` elsewhere: what the Studio's keys use.
const COMMAND: KeyCode = if cfg!(target_os = "macos") {
    KeyCode::SuperLeft
} else {
    KeyCode::ControlLeft
};

fn set_palette_text(w: &mut World, text: &str) {
    let Some(input) = w.resource::<PaletteState>().input() else {
        return;
    };
    if let Some(mut e) = w.get_mut::<EditableText>(input) {
        e.editor_mut().set_text(text);
        e.queue_edit(bevy::text::TextEdit::TextEnd(false));
    }
}

fn shot(w: &mut World, dir: &Option<PathBuf>, name: &str) {
    let Some(dir) = dir else { return };
    let _ = fs::create_dir_all(dir);
    let path = dir.join(format!("{name}.png"));
    w.commands()
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
    w.flush();
}

/// A builder for the program: steps in order.
struct Prog(Vec<Step>);

impl Prog {
    fn act(
        &mut self,
        gap: u32,
        name: &str,
        f: impl FnMut(&mut World, &mut Report) + Send + Sync + 'static,
    ) {
        self.0.push(Step::Act(gap, name.to_string(), Box::new(f)));
    }

    fn until(
        &mut self,
        what: &str,
        secs: u64,
        f: impl FnMut(&mut World) -> bool + Send + Sync + 'static,
    ) {
        self.0.push(Step::Wait(
            what.to_string(),
            Duration::from_secs(secs),
            Box::new(f),
        ));
    }

    /// A picture, taken after the UI settled, and a wait for the file to be written.
    fn shot(&mut self, dir: &Option<PathBuf>, name: &'static str) {
        let dir = dir.clone();
        self.act(10, &format!("shot {name}"), move |w, _| shot(w, &dir, name));
        self.act(8, "after the shot", |_, _| {});
    }

    /// Opens the palette, types `query`, checks which command is highlighted, runs it.
    fn palette(
        &mut self,
        query: &str,
        id: &'static str,
        check: impl FnMut(&mut World, &mut Report) + Send + Sync + 'static,
    ) {
        let q = query.to_string();
        self.act(6, "open the palette", |w, _| {
            chord(w, &[KeyCode::ControlLeft], KeyCode::KeyK, true)
        });
        self.act(1, "release", |w, _| {
            chord(w, &[KeyCode::ControlLeft], KeyCode::KeyK, false)
        });
        let text = q.clone();
        self.act(3, "type the query", move |w, _| set_palette_text(w, &text));
        self.act(4, "run the highlighted command", move |w, r| {
            let st = w.resource::<PaletteState>();
            let selected = st.selected_id();
            r.ok(
                st.is_open() && selected.as_deref() == Some(id),
                format!("the palette highlights `{id}` for \"{q}\" (got {selected:?})"),
            );
            chord(w, &[], KeyCode::Enter, true);
        });
        self.act(1, "release enter", |w, _| {
            chord(w, &[], KeyCode::Enter, false)
        });
        self.act(6, "check", check);
    }

    /// A key chord, held for a frame.
    fn keys(&mut self, mods: &'static [KeyCode], key: KeyCode, gap: u32) {
        self.act(gap, "press", move |w, _| chord(w, mods, key, true));
        self.act(1, "release", move |w, _| chord(w, mods, key, false));
    }
}

fn find_field(w: &mut World, rel: &str, path: &str) -> Option<Entity> {
    let path: DocPath = path.parse().ok()?;
    w.query::<(Entity, &DocField)>()
        .iter(w)
        .find(|(_, f)| f.rel == rel && f.path == path)
        .map(|(e, _)| e)
}

fn page_ready(w: &World, p: Panel) -> bool {
    let ui = w.resource::<InspectorUi>();
    ui.panel == p && ui.details(p).is_some()
}

fn disk(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_default()
}

// ---- the program ------------------------------------------------------------------------------

fn program(root: &Path, shots: Option<PathBuf>) -> Vec<Step> {
    let mut p = Prog(Vec::new());
    let root = root.to_path_buf();

    // ---- 1. the hub ---------------------------------------------------------------------------
    p.until("the hub", 60, |w| {
        studio(w).revs.hub > 0 && !studio(w).is_open()
    });
    p.act(12, "the hub shows the recents", |w, r| {
        let s = studio(w);
        r.ok(
            !s.is_open(),
            "the Studio starts at the hub, no project open",
        );
        r.ok(
            s.recents.entries().len() == 2,
            "the hub has the two recent projects (read from the per-user directory)",
        );
        r.ok(
            !w.resource::<InspectorUi>().open,
            "the shell is closed while there is no project",
        );
        let rows = w
            .query::<&Clickable>()
            .iter(w)
            .filter(|c| matches!(c.command, StudioCommand::OpenProject(_)))
            .count();
        r.ok(
            rows == 2,
            format!("the hub draws a row per recent project ({rows})"),
        );
    });
    p.shot(&shots, "hub");

    // ---- 2. open the project ------------------------------------------------------------------
    {
        let root = root.clone();
        p.act(0, "open the fixture project", move |w, _| {
            w.write_message(StudioCommand::OpenProject(root.clone()));
        });
    }
    p.until("the project and the Assets page", 60, |w| {
        studio(w).is_open() && page_ready(w, pages::ASSETS)
    });
    p.act(8, "the workspace", |w, r| {
        r.ok(
            studio(w).session().is_some_and(|s| s.name() == "demo"),
            "the project opened",
        );
        r.ok(
            studio(w).recents.entries()[0].name == "demo",
            "it is the most recent project now",
        );
        r.ok(
            w.resource::<InspectorUi>().open,
            "the shell opened with the project",
        );
        r.ok(
            studio(w).window_title() == "Prism Studio · demo",
            "the window title names the project",
        );
        let registry = w.resource::<PageRegistry>();
        r.ok(
            pages::ALL.iter().all(|p| registry.has_page(*p)),
            "the four Studio pages are registered in the shell",
        );
    });

    // ---- 3. every Studio page, by the palette ------------------------------------------------
    for (page, title) in [
        (pages::ASSETS, "Assets"),
        (pages::HIERARCHY, "Hierarchy"),
        (pages::BUILD, "Build"),
        (pages::CONSOLE, "Console"),
    ] {
        p.act(2, "away from the page", |w, _| {
            w.write_message(InspectorUiCommand::Show(Panel::Materials));
        });
        p.until("the Materials page", 10, |w| {
            page_ready(w, Panel::Materials)
        });
        let id: &'static str = Box::leak(format!("panel.{}", page.id()).into_boxed_str());
        let query = format!("Studio: {title}");
        p.palette(&query.clone(), id, move |w, r| {
            let open = w.resource::<PaletteState>().is_open();
            let ui = w.resource::<InspectorUi>();
            r.ok(
                ui.panel == page,
                format!(
                    "the palette opens {title} ({:?} shows, palette open: {open})",
                    ui.panel
                ),
            );
            let cmd = w
                .resource::<CommandRegistry>()
                .get(id)
                .map(|c| c.title.clone());
            r.ok(
                cmd.as_deref() == Some(query.as_str()),
                format!("the palette's entry is titled \"{query}\" ({cmd:?})"),
            );
        });
        p.until("the page is ready", 10, move |w| page_ready(w, page));
    }

    // ---- 4. every Studio page, by its shortcut -----------------------------------------------
    const CS: &[KeyCode] = &[KeyCode::ControlLeft, KeyCode::ShiftLeft];
    for (page, key, name) in [
        (pages::ASSETS, KeyCode::KeyA, "Ctrl+Shift+A"),
        (pages::HIERARCHY, KeyCode::KeyH, "Ctrl+Shift+H"),
        (pages::BUILD, KeyCode::KeyB, "Ctrl+Shift+B"),
        (pages::CONSOLE, KeyCode::KeyC, "Ctrl+Shift+C"),
    ] {
        p.act(2, "away from the page", |w, _| {
            w.write_message(InspectorUiCommand::Show(Panel::Materials));
        });
        p.until("the Materials page", 10, |w| {
            page_ready(w, Panel::Materials)
        });
        p.keys(CS, key, 3);
        p.until("the page is ready", 10, move |w| page_ready(w, page));
        p.act(1, "shortcut check", move |w, r| {
            r.ok(
                w.resource::<InspectorUi>().panel == page,
                format!("{name} opens {}", page.id()),
            );
        });
    }
    // The group by Ctrl+7 too (the Studio is the seventh tab).
    p.act(2, "away", |w, _| {
        w.write_message(InspectorUiCommand::Show(Panel::Materials));
    });
    p.until("the Materials page", 10, |w| {
        page_ready(w, Panel::Materials)
    });
    p.keys(&[KeyCode::ControlLeft], KeyCode::Digit7, 3);
    p.act(8, "Ctrl+7", |w, r| {
        let ui = w.resource::<InspectorUi>();
        r.ok(
            pages::is_studio_page(ui.panel),
            format!("Ctrl+7 opens the Studio group ({:?})", ui.panel),
        );
    });

    // ---- 5. a build that fails, then one that works ------------------------------------------
    p.palette("Build project", "studio.build", |w, r| {
        r.ok(
            session(w).has_built(),
            "the palette's Build command started Cargo",
        );
    });
    p.until("the build to start", 20, |w| {
        session(w).build_running() || session(w).build_state().finished.is_some()
    });
    p.act(2, "the Build page opened itself", |w, r| {
        r.ok(
            w.resource::<InspectorUi>().panel == pages::BUILD,
            "starting a build shows the Build page",
        );
    });
    p.until("the build to finish", 240, |w| {
        !session(w).build_running() && session(w).build_state().finished.is_some()
    });
    p.act(12, "the failure, with its file and line", |w, r| {
        let st = session(w).build_state();
        r.ok(st.finished.as_ref().map(|f| f.outcome) == Some(Outcome::Failed), "the build of the broken crate failed");
        r.ok(st.errors() == 1, format!("with one error ({})", st.errors()));
        let place = st.diagnostics.iter().find(|d| !d.is_summary()).and_then(|d| d.primary_span()).map(|s| (s.file.clone(), s.line_start));
        r.ok(place == Some(("src/main.rs".to_string(), 2)), format!("at src/main.rs:2 ({place:?})"));
        let rows = w.query::<&Clickable>().iter(w).filter(|c| matches!(&c.command, StudioCommand::OpenDocument { rel, line: Some(2) } if rel == "src/main.rs")).count();
        r.ok(rows == 1, format!("the Build page lists it as a row that opens src/main.rs at line 2 ({rows})"));
    });
    p.shot(&shots, "shell_build_failed");
    p.act(0, "click the diagnostic", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "src/main.rs".into(),
            line: Some(2),
        });
    });
    p.until("src/main.rs to open", 10, |w| {
        session(w).docs().get("src/main.rs").is_some()
    });
    p.act(8, "the file opened at the line", |w, r| {
        let s = studio(w);
        r.ok(
            s.session().unwrap().docs().active() == Some("src/main.rs"),
            "the error opened its file as the active document",
        );
        r.ok(
            s.view.focus_line == Some(("src/main.rs".into(), 2)),
            "the text view marks line 2",
        );
    });
    p.shot(&shots, "document_text_focus");
    // Fix it in its document (a typing session), save with the key, build again.
    p.act(0, "fix the type error", |w, r| {
        let mut s = w.resource_mut::<Studio>();
        let doc = s
            .session
            .as_mut()
            .unwrap()
            .docs_mut()
            .get_mut("src/main.rs")
            .unwrap();
        r.ok(doc.type_text(FIXED).is_ok(), "typing the fix is accepted");
        s.revs.bar += 1;
        s.revs.doc += 1;
    });
    p.act(4, "the document is dirty", |w, r| {
        r.ok(
            session(w)
                .docs()
                .get("src/main.rs")
                .is_some_and(|d| d.is_dirty()),
            "src/main.rs is dirty after the edit",
        );
        r.ok(
            studio(w).window_title().ends_with("main.rs •"),
            format!("the title shows the dot ({})", studio(w).window_title()),
        );
    });
    p.keys(&[COMMAND], KeyCode::KeyS, 2);
    {
        let root = root.clone();
        p.act(8, "saved", move |w, r| {
            r.ok(
                disk(&root, "src/main.rs") == FIXED,
                "the key saved src/main.rs",
            );
            r.ok(!studio(w).any_unsaved(), "nothing is unsaved");
        });
    }
    p.palette("Build project", "studio.build", |_, _| {});
    p.until("the second build to finish", 240, |w| {
        !session(w).build_running() && session(w).build_state().finished.is_some()
    });
    p.act(8, "success", |w, r| {
        r.ok(
            session(w).build_state().succeeded(),
            "the fixed crate builds",
        );
        r.ok(!session(w).build_is_stale(), "the build is not stale");
    });
    p.shot(&shots, "shell_build_ok");

    // ---- 6. a material: drag, one undo step, save, undo, redo ---------------------------------
    p.act(0, "open the material", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: MAT.into(),
            line: None,
        });
    });
    p.until("the value tree", 10, |w| {
        find_field(w, MAT, "params/moss_amount").is_some()
    });
    p.act(6, "the tree has a number field", |w, r| {
        let f = find_field(w, MAT, "params/moss_amount").unwrap();
        r.ok(
            w.get::<NumberField>(f)
                .is_some_and(|n| (n.value - 0.6).abs() < 1e-6),
            "params/moss_amount is a number field showing 0.6",
        );
        r.ok(
            find_field(w, MAT, "params/uv_scale/#0").is_some(),
            "tuple elements have their own fields",
        );
        r.ok(
            find_field(w, MAT, "type").is_some(),
            "a string value has a text field",
        );
    });
    p.act(0, "drag the value", |w, _| {
        let f = find_field(w, MAT, "params/moss_amount").unwrap();
        for (v, last) in [(0.7f32, false), (0.8, false), (0.85, true)] {
            // A real drag moves the field itself and then reports; do both.
            if let Some(mut n) = w.get_mut::<NumberField>(f) {
                n.value = v;
            }
            w.trigger(bevy::ui_widgets::ValueChange {
                source: f,
                value: v,
                is_final: last,
            });
        }
    });
    p.act(6, "the edit", |w, r| {
        let text = doc_text(w, MAT);
        r.ok(
            text.contains("moss_amount: 0.85,   // wet"),
            "the value changed in place and its comment stayed",
        );
        r.ok(
            prism_doc::diff_lines(ROCK, &text) == (1, 1),
            format!(
                "one line of the file changed ({:?})",
                prism_doc::diff_lines(ROCK, &text)
            ),
        );
        let d = session(w).docs().get(MAT).unwrap();
        r.ok(
            d.is_dirty() && d.history().labels.len() == 1,
            format!(
                "dirty, and the drag is one undo step ({:?})",
                d.history().labels
            ),
        );
        r.ok(
            studio(w).window_title().ends_with("rock.mat.ron •"),
            "the window title has the dirty dot",
        );
    });
    p.shot(&shots, "document_dirty");
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    p.act(6, "undone", |w, r| {
        r.ok(
            doc_text(w, MAT) == ROCK && !session(w).docs().get(MAT).unwrap().is_dirty(),
            "Cmd+Z restores the text and the document is clean again",
        );
    });
    p.keys(&[COMMAND, KeyCode::ShiftLeft], KeyCode::KeyZ, 2);
    p.act(6, "redone", |w, r| {
        r.ok(
            doc_text(w, MAT).contains("0.85") && session(w).docs().get(MAT).unwrap().is_dirty(),
            "Cmd+Shift+Z puts the edit back",
        );
    });
    p.keys(&[COMMAND], KeyCode::KeyS, 2);
    {
        let root = root.clone();
        p.act(8, "saved", move |w, r| {
            let on_disk = disk(&root, MAT);
            r.ok(
                prism_doc::diff_lines(ROCK, &on_disk) == (1, 1) && on_disk.contains("// wet"),
                "the saved file differs by one line and keeps its comments",
            );
            r.ok(
                !session(w).docs().get(MAT).unwrap().is_dirty(),
                "saved: clean",
            );
        });
    }

    // ---- 7. a file changed by another program ------------------------------------------------
    {
        let root = root.clone();
        p.act(
            0,
            "another program writes the file (clean document)",
            move |_, _| {
                fs::write(root.join(MAT), ROCK.replace("0.6", "0.3")).unwrap();
            },
        );
    }
    p.until("the clean document to reload by itself", 20, |w| {
        doc_text(w, MAT).contains("moss_amount: 0.3")
    });
    p.act(4, "no question was asked", |w, r| {
        r.ok(
            studio(w).prompts.is_empty() && !session(w).docs().get(MAT).unwrap().is_dirty(),
            "a clean document reloads silently",
        );
    });
    p.act(0, "edit again", |w, _| {
        let f = find_field(w, MAT, "params/moss_amount").unwrap();
        w.trigger(bevy::ui_widgets::ValueChange {
            source: f,
            value: 0.7f32,
            is_final: true,
        });
    });
    {
        let root = root.clone();
        p.act(
            4,
            "another program writes the file (dirty document)",
            move |_, _| {
                fs::write(root.join(MAT), ROCK.replace("\"rock\"", "\"granite\"")).unwrap();
            },
        );
    }
    p.until("the question", 20, |w| {
        studio(w).prompts.front() == Some(&Prompt::External(MAT.into()))
    });
    p.act(8, "asked, not overwritten", |w, r| {
        let d = session(w).docs().get(MAT).unwrap();
        r.ok(
            d.text().contains("0.7") && matches!(d.external(), Some(External::Changed { .. })),
            "a dirty document keeps its edits and records the change on disk",
        );
    });
    p.shot(&shots, "external_prompt");
    p.act(0, "keep mine", |w, _| {
        w.write_message(StudioCommand::Answer(Answer::KeepMine));
    });
    p.keys(&[COMMAND], KeyCode::KeyS, 4);
    {
        let root = root.clone();
        p.act(8, "mine was written", move |w, r| {
            r.ok(
                disk(&root, MAT).contains("moss_amount: 0.7")
                    && disk(&root, MAT).contains("\"rock\""),
                "keep mine, then save, wrote my version",
            );
            r.ok(studio(w).prompts.is_empty(), "the question is gone");
        });
    }

    // ---- 8. closing with unsaved changes asks ------------------------------------------------
    p.act(0, "edit and close", |w, _| {
        let f = find_field(w, MAT, "params/moss_amount").unwrap();
        w.trigger(bevy::ui_widgets::ValueChange {
            source: f,
            value: 0.1f32,
            is_final: true,
        });
    });
    p.keys(&[COMMAND], KeyCode::KeyW, 4);
    p.act(8, "the close question", |w, r| {
        r.ok(
            studio(w).prompts.front() == Some(&Prompt::CloseDocument(MAT.into())),
            "closing a dirty document asks first",
        );
        r.ok(
            session(w).docs().get(MAT).is_some(),
            "the document is still open",
        );
    });
    p.act(0, "cancel", |w, _| {
        w.write_message(StudioCommand::Answer(Answer::Cancel));
    });
    p.act(6, "cancelled", |w, r| {
        r.ok(
            session(w).docs().get(MAT).is_some_and(|d| d.is_dirty()),
            "Cancel keeps the document and its edit",
        );
    });
    p.act(0, "close again, do not save", |w, _| {
        w.write_message(StudioCommand::CloseDocument(None));
    });
    p.act(6, "discard", |w, _| {
        w.write_message(StudioCommand::Answer(Answer::Discard));
    });
    {
        let root = root.clone();
        p.act(8, "closed", move |w, r| {
            r.ok(
                session(w).docs().get(MAT).is_none(),
                "Don't save closes the document",
            );
            r.ok(
                disk(&root, MAT).contains("moss_amount: 0.7"),
                "and the file is as it was saved",
            );
        });
    }

    // ---- 9. ownership ------------------------------------------------------------------------
    p.act(0, "an editor-owned and a game material", |w, r| {
        use bevy::ecs::system::RunSystemOnce;
        let game = w
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        let owned = w
            .run_system_once(|mut m: OwnedAssets<StandardMaterial>| {
                m.add(StandardMaterial::default())
            })
            .expect("the system ran");
        w.insert_resource(bevy_prism::inspector_core::InspectorEnabled(true));
        bevy_prism::inspector_core::refresh_now(w);
        let listed = w
            .run_system_once(|i: bevy_prism::inspector_core::Inspector| {
                i.materials().map(|m| m.id).collect::<Vec<_>>()
            })
            .expect("the system ran");
        r.ok(
            listed.contains(&game.id().untyped()),
            "Prism's model lists a material of the world as it is",
        );
        r.ok(
            !listed.contains(&owned.id().untyped()),
            "and leaves out the one the Studio made through OwnedAssets",
        );
    });

    // ---- 10. back to the hub -----------------------------------------------------------------
    p.palette("Close project", "studio.close_project", |w, r| {
        r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        r.ok(!w.resource::<InspectorUi>().open, "and closes the shell");
    });
    p.act(8, "done", |_, _| {});
    p.0
}
