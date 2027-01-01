//! The scripted check (`PRISM_STUDIO_CHECK=1`), in the style of Prism's `PRISM_INSPECTOR_CHECK`.
//!
//! The real binary, in a real window, driven by real key messages and the palette's own input:
//!
//! 1. starts at the **hub** with two recent projects (one of them gone);
//!    and drives **Open… and New… through the dialog seam** (a fake that answers after 1.5 s, asked
//!    from the IO pool like the native one): the hub says what it waits for, the frames keep
//!    coming, the project opens or is created in the background; a **watchdog** fails the whole
//!    check if the loop stops for 20 s (the hub freeze);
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
//! After the viewport (S5) and the hosted panels (S6) it runs the **instances** (S8,
//! `check/instances.rs`): the Studio 0.2 gate scenario (a pedestal prefab, a red variant, three
//! instances with overrides, Apply to prefab, the undo of the group, a clean diff). Then the check
//! **plays a game** (S7, `check/play.rs`): Cmd+R builds and
//! launches a fixture game, the link says hello, the Console, the profiler strip, play mode and
//! the status item show it, a saved asset is confirmed as reloaded, Restart, Stop, a crash and a
//! build that fails.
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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::Options;
use crate::browser::{AssetCmd, Confirm, Mode, NameAction};
use crate::commands::StudioCommand;
use crate::dialogs::{DialogBackend, DialogKind};
use crate::model::{Answer, Prompt, Studio};
use crate::ownership::EditorOwned;
use crate::ownership::OwnedAssets;
use crate::pages;
use crate::ui::Clickable;
use crate::workspace::DocField;

const MAT: &str = "assets/materials/rock.mat.ron";
const MOSSY: &str = "assets/materials/mossy.mat.ron";
/// What the rock material is after the document steps (moss_amount saved at 0.7).
const ROCK_AFTER_EDITS: &str = "// A rock for the check.\n(\n    type: \"rock\",\n    params: (\n        moss_amount: 0.7,   // wet\n        uv_scale: (3.0, 2.0),\n    ),\n    textures: ( moss: \"textures/moss.png\" ),\n)\n";
const ROCK: &str = "// A rock for the check.\n(\n    type: \"rock\",\n    params: (\n        moss_amount: 0.6,   // wet\n        uv_scale: (3.0, 2.0),\n    ),\n    textures: ( moss: \"textures/moss.png\" ),\n)\n";
const BROKEN: &str =
    "fn main() {\n    let answer: i32 = \"forty-two\";\n    println!(\"{answer}\");\n}\n";
const FIXED: &str = "fn main() {\n    let answer: i32 = 42;\n    println!(\"{answer}\");\n}\n";

mod codex;
mod d1;
mod data;
mod dock;
mod edit2d;
mod export_check;
mod export_form;
mod fields;
mod gamepreview;
mod h1;
mod history;
mod hosted;
mod i1;
mod i2;
mod i3;
mod i4;
mod i5;
mod i6;
mod i7;
mod i8;
mod input;
mod instances;
mod k1;
mod k2;
mod k2fix;
mod k2fixvolley;
mod k3;
mod k4;
mod k5;
mod layout2;
mod market;
mod menus;
mod perf;
mod pkgassets;
mod play;
mod prefabs;
mod problems;
mod residents;
mod review1c;
mod s11;
mod s12;
mod s13;
mod secrets;
mod sh2;
mod sh3;
mod sound;
mod templates_check;
mod trama;
mod ui;
mod ux2a;
mod viewport;
mod volley;
mod vpbar;
mod walkmap;
mod welcome;

/// Publishes the seed packages (`packages/`) into the check's registry, so that a project that
/// installs one (Volley uses `prism.prototype-materials`) resolves it without the real `~/.prism`.
fn seed_registry(home: &Path) {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
    let Ok(mut reg) = prism_studio_core::pkg::Registry::open(home) else {
        return;
    };
    if let Ok(rd) = fs::read_dir(packages) {
        for e in rd.flatten().filter(|e| e.path().is_dir()) {
            let _ = reg.publish_local(&e.path());
        }
    }
}

/// The scripted check.
pub struct Check {
    root: PathBuf,
    shots: Option<PathBuf>,
    /// `PRISM_STUDIO_VIEWPORT_BUDGET`: the viewport's budget run instead of the check.
    budget: bool,
}

impl Check {
    /// `Some` when `PRISM_STUDIO_CHECK` is set: makes the fixture and points the Studio at a
    /// temporary configuration directory.
    pub fn from_env(options: &mut Options) -> Option<Check> {
        let budget = std::env::var_os("PRISM_STUDIO_VIEWPORT_BUDGET").is_some();
        if !budget {
            std::env::var_os("PRISM_STUDIO_CHECK")?;
        }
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
        // S3: textures that are real images (the thumbnails decode them) and a second referrer.
        fs::create_dir_all(root.join("assets/textures/ui")).expect("the fixture's directory");
        let png = |rel: &str, w: u32, h: u32, k: u8| {
            let img = image::RgbImage::from_fn(w, h, |x, y| {
                image::Rgb([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, k])
            });
            img.save(root.join(rel)).expect("a fixture image");
        };
        png("assets/textures/moss.png", 160, 96, 40);
        png("assets/textures/ui/icon.png", 32, 32, 200);
        write(
            MOSSY,
            "// Inherits from rock and shows the moss.\n( parent: \"materials/rock.mat.ron\", params: ( moss_amount: 0.9 ), textures: ( moss: \"textures/moss.png\" ) )\n",
        );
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
        // the tour is not offered in the scenarios that are not about it (`welcome` resets this)
        prism_studio_core::onboarding::Onboarding {
            tour_done: true,
            welcomed: true,
            ..Default::default()
        }
        .save(&config)
        .expect("the onboarding state");
        options.config_dir = Some(config.clone());
        options.project = None;
        // SAFETY: called first thing in `main`, before Bevy starts any thread.
        unsafe {
            std::env::set_var("CARGO_TARGET_DIR", tmp.join("target"));
            // the Volley this check plays starts at its main menu; the scenarios go straight to the round
            std::env::set_var("VOLLEY_NO_MENU", "1");
            // the autosave of a dirty document, about every 30 s, is shortened for the check (S10)
            std::env::set_var("PRISM_STUDIO_AUTOSAVE_MS", "500");
            // the registry of packages (K1) is the check's own: `~/.prism` is never read or written
            std::env::set_var("PRISM_HOME", tmp.join("prism-home"));
            std::env::set_var(
                bevy_prism::inspector::theme::PREFS_ENV,
                config.join("ui.ron"),
            );
        }
        seed_registry(&tmp.join("prism-home"));
        if budget {
            write(viewport::BIG, &viewport::big_scene(2000));
        }
        Some(Check {
            root,
            shots: std::env::var_os("PRISM_STUDIO_SHOTS").map(PathBuf::from),
            budget,
        })
    }

    /// Adds the check's program to the app. The loop runs every frame while it does.
    pub fn install(self, app: &mut App) {
        watchdog();
        float_window();
        data::register(app);
        let program = if self.budget {
            viewport::budget(&self.root)
        } else {
            program(&self.root, self.shots.clone())
        };
        app.insert_resource(WinitSettings::game())
            .insert_resource(Runner {
                steps: program,
                at: 0,
                waited: 0,
                since: Instant::now(),
                report: Report::default(),
                root: self.root,
            })
            .add_systems(First, stamp_frame)
            .add_systems(Last, run);
    }
}

/// When the main schedule of this frame began (`First`), for the typing check's timings.
static FRAME_START: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

fn stamp_frame() {
    *FRAME_START.lock().unwrap() = Some(Instant::now());
}

/// Milliseconds the frame's main schedule has taken so far (read from the runner, in `Last`).
fn frame_ms() -> f64 {
    FRAME_START
        .lock()
        .unwrap()
        .map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0)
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

/// Frames drawn so far (the watchdog's heartbeat).
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// Fails the check, and the process, if the frame loop stops. A window that waits for something
/// inside a system (the hub freeze) never draws again, and nothing else would say so. The first
/// frames get a long grace period: a cold start compiles shaders in Apple's Metal service, which
/// takes minutes on a machine under heavy load; later it is 20 seconds.
fn watchdog() {
    let _ = std::thread::Builder::new()
        .name("check-watchdog".into())
        .spawn(|| {
            let (mut last, mut since) = (u64::MAX, Instant::now());
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let now = FRAMES.load(Ordering::Relaxed);
                let limit = if now < 30 { 240 } else { 20 };
                if now != last {
                    (last, since) = (now, Instant::now());
                } else if since.elapsed() > Duration::from_secs(limit) {
                    eprintln!(
                        "PRISM_STUDIO_CHECK FAIL: the frame loop stopped for {limit} s (frame {now}): \
                         something waits inside a system"
                    );
                    std::process::exit(1);
                }
            }
        });
}

/// Volley's binary, built with its `studio` feature (`PRISM_STUDIO_VOLLEY_EXE`, or `target/debug/volley`
/// of the checkout): a copy of it as it was when first asked for. K3 builds a changed copy of Volley into
/// the same target folder, and the scenarios after it play the real one.
fn volley_exe() -> Option<PathBuf> {
    static EXE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    EXE.get_or_init(|| {
        let built = std::env::var_os("PRISM_STUDIO_VOLLEY_EXE")
            .map(PathBuf::from)
            .or_else(|| volley::find().map(|d| d.join("target/debug/volley")))
            .filter(|p| p.is_file())?;
        let dir = std::env::temp_dir()
            .join(format!("prism_studio_check_{}", std::process::id()))
            .join("volley-exe");
        fs::create_dir_all(&dir).ok()?;
        let copy = dir.join("volley");
        fs::copy(&built, &copy).ok()?;
        Some(copy)
    })
    .clone()
}

/// The window was a tile for a moment and has the size of one: [`restore_size`] gives it its own back.
static FLOATED: AtomicBool = AtomicBool::new(false);

/// Once the window floats, asks for the size the Studio opens with.
fn restore_size(world: &mut World) {
    if !FLOATED.swap(false, Ordering::Relaxed) {
        return;
    }
    let mut q = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
    if let Ok(mut win) = q.single_mut(world) {
        let now = (win.width(), win.height());
        win.resolution.set(1440.0, 900.0);
        eprintln!("check: the window was {now:?}, back to 1440 x 900");
    }
}

/// Takes the check's own window out of a tiling window manager (AeroSpace), which would give it the
/// size of a tile instead of the one the steps ask for. The user's other windows are left alone.
#[cfg(target_os = "macos")]
fn float_window() {
    let _ = std::thread::Builder::new()
        .name("check-float".into())
        .spawn(|| {
            let aerospace = |args: &[&str]| {
                std::process::Command::new("aerospace")
                    .args(args)
                    .stderr(std::process::Stdio::null())
                    .output()
            };
            let pid = std::process::id().to_string();
            for _ in 0..240 {
                // not installed: nothing tiles the window
                let Ok(out) = aerospace(&[
                    "list-windows",
                    "--monitor",
                    "all",
                    "--pid",
                    &pid,
                    "--format",
                    "%{window-id}",
                ]) else {
                    return;
                };
                let ids = String::from_utf8_lossy(&out.stdout).to_string();
                if let Some(id) = ids.lines().map(str::trim).find(|l| !l.is_empty()) {
                    let done = aerospace(&["layout", "--window-id", id, "floating"]);
                    let ok = done.is_ok_and(|o| o.status.success());
                    eprintln!("check: the window floats in AeroSpace ({ok})");
                    FLOATED.store(ok, Ordering::Relaxed);
                    return;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
}

#[cfg(not(target_os = "macos"))]
fn float_window() {}

fn run(world: &mut World) {
    FRAMES.fetch_add(1, Ordering::Relaxed);
    restore_size(world);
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
                    if std::env::var_os("PRISM_STUDIO_CHECK_TRACE").is_some() {
                        // what a frame costs and how much is alive: a session must not get slower
                        eprintln!(
                            "STEP {name} [{:.1} ms, {} entities]",
                            frame_ms(),
                            world.entities().count_spawned()
                        );
                    }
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
        KeyCode::Backspace => (Key::Backspace, None),
        KeyCode::Tab => (Key::Tab, None),
        KeyCode::End => (Key::End, None),
        KeyCode::Home => (Key::Home, None),
        KeyCode::Delete => (Key::Delete, None),
        KeyCode::PageUp => (Key::PageUp, None),
        KeyCode::PageDown => (Key::PageDown, None),
        KeyCode::ArrowUp => (Key::ArrowUp, None),
        KeyCode::ArrowDown => (Key::ArrowDown, None),
        KeyCode::ArrowLeft => (Key::ArrowLeft, None),
        KeyCode::ArrowRight => (Key::ArrowRight, None),
        KeyCode::F2 => (Key::F2, None),
        KeyCode::F3 => (Key::F3, None),
        KeyCode::F12 => (Key::F12, None),
        KeyCode::Space => (Key::Space, Some(" ".into())),
        KeyCode::Period => (Key::Character(".".into()), Some(".".into())),
        KeyCode::Comma => (Key::Character(",".into()), Some(",".into())),
        KeyCode::Slash => (Key::Character("/".into()), Some("/".into())),
        KeyCode::BracketLeft => (Key::Character("[".into()), Some("[".into())),
        KeyCode::BracketRight => (Key::Character("]".into()), Some("]".into())),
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
            chord(w, &[COMMAND], KeyCode::KeyK, true)
        });
        self.act(1, "release", |w, _| {
            chord(w, &[COMMAND], KeyCode::KeyK, false)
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

/// Whether `p` is the panel the user is looking at: the shown tab of its dock, or the page of the zone.
fn is_on(w: &World, p: Panel) -> bool {
    if crate::dock::page_of(p.id()).is_some() {
        return w.resource::<crate::dock::DockState>().shown(p.id());
    }
    w.resource::<InspectorUi>().panel == p
}

/// The fixture project as it is, copied beside it: `fresh` goes back to it between scenarios, so a
/// scenario that leaves files, documents or panels behind cannot fail the next (57d).
fn snapshot(p: &mut Prog, root: &Path) {
    let (root, snap) = (root.to_path_buf(), snapshot_dir(root));
    p.act(0, "snapshot the fixture project", move |_, _| {
        let _ = fs::remove_dir_all(&snap);
        volley::copy_dir(&root, &snap);
    });
}

fn snapshot_dir(root: &Path) -> PathBuf {
    root.with_file_name("demo_snapshot")
}

/// Close the project, put the snapshot's files back, open it again: every scenario starts on the
/// same disk and the same session.
fn fresh(p: &mut Prog, root: &Path) {
    let (root, snap) = (root.to_path_buf(), snapshot_dir(root));
    p.act(0, "isolate: close the project", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    // (a dirty document asks first: the next scenario does not want what this one left)
    p.act(2, "isolate: discard what is unsaved", |w, _| {
        w.write_message(StudioCommand::Answer(Answer::Discard));
    });
    p.until("isolate: back at the hub", 30, |w| !studio(w).is_open());
    {
        let root = root.clone();
        p.act(
            0,
            "isolate: restore the files, open the project",
            move |w, _| {
                let _ = fs::remove_dir_all(&root);
                volley::copy_dir(&snap, &root);
                w.write_message(StudioCommand::OpenProject(root.clone()));
            },
        );
    }
    p.until("isolate: the project and the Assets page", 60, |w| {
        studio(w).is_open() && page_ready(w, pages::ASSETS)
    });
    // the layout is the user's, not the project's: it outlives the close, so put it back too
    p.act(2, "isolate: the default layout", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Reset));
    });
    p.until("isolate: the Assets page again", 30, |w| {
        page_ready(w, pages::ASSETS)
    });
}

/// A Studio panel of the dock tree is on screen with its body built; a page of the shell's zone is
/// the one the zone shows.
fn page_ready(w: &World, p: Panel) -> bool {
    if crate::dock::page_of(p.id()).is_some() {
        let d = w.resource::<crate::dock::DockState>();
        return d.shown(p.id())
            && d.body(p.id())
                .is_some_and(|b| w.get::<Children>(b).is_some());
    }
    let ui = w.resource::<InspectorUi>();
    ui.panel == p && ui.details(p).is_some()
}

fn disk(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_default()
}

fn acmd(w: &mut World, c: AssetCmd) {
    w.write_message(StudioCommand::Assets(c));
}

fn rows(w: &World) -> Vec<String> {
    studio(w)
        .browser
        .rows
        .iter()
        .map(|r| r.path.clone())
        .collect()
}

fn on_disk(root: &Path, rel: &str) -> bool {
    root.join("assets").join(rel).exists()
}

/// A pause of `secs` (the watcher's echo of what the Studio just wrote arrives in it).
fn pause(p: &mut Prog, what: &str, secs: f32) {
    let mut t0: Option<Instant> = None;
    p.until(what, 20, move |_| {
        t0.get_or_insert_with(Instant::now).elapsed().as_secs_f32() >= secs
    });
}

fn name_prompt(p: &mut Prog, text: &'static str) {
    p.until("the name prompt", 10, |w| {
        matches!(studio(w).prompts.front(), Some(Prompt::Name))
    });
    p.act(2, "type a name", move |w, _| {
        acmd(w, AssetCmd::EntryText(text.into()))
    });
}

/// The asset browser: views, search, filters, create, rename with the referrer rewritten, the
/// group undo, delete with "used by", the dependency view, import settings, a drop on a folder.
fn s3(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    use crate::assets_ui::probe;
    const CS: &[KeyCode] = &[KeyCode::ControlLeft, KeyCode::ShiftLeft];
    let root = root.to_path_buf();

    // The Assets page, once the library has loaded in the background.
    p.act(2, "away from the page", |w, _| {
        w.write_message(InspectorUiCommand::Show(Panel::Materials));
    });
    p.until("the Materials page", 10, |w| {
        page_ready(w, Panel::Materials)
    });
    p.keys(CS, KeyCode::KeyA, 2);
    p.until("the asset library and the page", 30, |w| {
        page_ready(w, pages::ASSETS)
            && session(w).library_status() == prism_studio_core::session::LibraryStatus::Ready
            && probe::content_cells(w).0 > 0
    });
    p.act(6, "the root", |w, r| {
        let rows = rows(w);
        r.ok(
            rows == ["materials", "textures"],
            format!("the root shows its folders ({rows:?})"),
        );
        let b = &studio(w).browser;
        r.ok(
            b.total == 4 && b.counts.len() == 2,
            format!("4 assets of 2 kinds ({} of {})", b.total, b.counts.len()),
        );
    });
    // Into textures: the grid has thumbnails made off the main thread.
    p.act(2, "go to textures", |w, _| {
        acmd(w, AssetCmd::GoTo("textures".into()))
    });
    p.until("a thumbnail", 20, |w| probe::thumbs_ready(w) >= 1);
    p.act(8, "the grid", |w, r| {
        let rows = rows(w);
        r.ok(
            rows == ["textures/ui", "textures/moss.png"],
            format!("the folder's contents, folders first ({rows:?})"),
        );
        r.ok(
            probe::thumbs_ready(w) >= 1,
            "the texture has its thumbnail (made by a worker, cached by hash)",
        );
        let thumbs = session(w).root().join(".prism/thumbs");
        let n = fs::read_dir(&thumbs).map(|d| d.count()).unwrap_or(0);
        r.ok(
            n >= 1,
            format!("the thumbnails are cached under .prism/thumbs ({n} files)"),
        );
    });
    p.shot(shots, "grid");

    // List view and a search.
    p.act(2, "back to the root, list view", |w, _| {
        acmd(w, AssetCmd::GoTo(String::new()));
        acmd(w, AssetCmd::SetMode(Mode::List));
    });
    p.act(4, "type in the search field", |w, r| {
        let ok = probe::set_search(w, "moss");
        r.ok(
            ok,
            format!("the search field takes text ({})", probe::search_debug(w)),
        );
    });
    p.until("the search ran", 10, |w| studio(w).browser.query == "moss");
    p.act(8, "the results", |w, r| {
        let rows = rows(w);
        r.ok(
            rows == ["textures/moss.png", "materials/mossy.mat.ron"],
            format!("the fuzzy search ranks the name first, across folders ({rows:?})"),
        );
        r.ok(studio(w).browser.flat, "a search is a flat result");
    });
    p.shot(shots, "list_search");
    // The kind chips.
    p.act(2, "clear the search, turn Textures on", |w, r| {
        probe::set_search(w, "");
        // (the kind chips are in the Type menu since UX1b, layout2 clicks them there: this
        // check drives the same command)
        acmd(w, AssetCmd::ToggleKind("Texture".into()));
        r.ok(true, "the Textures kind is turned on");
    });
    p.until("the chip applied", 10, |w| {
        studio(w).browser.kinds.contains("Texture") && studio(w).browser.query.is_empty()
    });
    p.act(6, "only textures", |w, r| {
        let rows = rows(w);
        r.ok(
            rows == ["textures/moss.png", "textures/ui/icon.png"],
            format!("the kind chip shows only that kind, from every folder ({rows:?})"),
        );
    });
    p.act(2, "All again", |w, _| {
        acmd(w, AssetCmd::ClearKinds);
    });
    p.until("all kinds", 10, |w| studio(w).browser.kinds.is_empty());

    // Create a folder and a material (the name prompt, the Enter key).
    p.act(2, "New folder", |w, _| acmd(w, AssetCmd::NewFolder));
    name_prompt(p, "stone");
    p.keys(&[], KeyCode::Enter, 2);
    {
        let root = root.clone();
        p.act(8, "the folder", move |w, r| {
            r.ok(
                root.join("assets/stone").is_dir(),
                "the new folder exists on disk",
            );
            r.ok(
                studio(w).prompts.is_empty() && studio(w).browser.single() == Some("stone"),
                "the prompt closed and the new folder is selected",
            );
            r.ok(
                session(w).project_undo().undo_label() == Some("New folder stone"),
                "it is on the project stack",
            );
        });
    }
    p.act(2, "into materials, New material", |w, _| {
        acmd(w, AssetCmd::GoTo("materials".into()));
        acmd(w, AssetCmd::NewMaterial);
    });
    name_prompt(p, "granite");
    p.keys(&[], KeyCode::Enter, 2);
    {
        let root = root.clone();
        p.act(8, "the material", move |w, r| {
            let text = disk(&root, "assets/materials/granite.mat.ron");
            r.ok(
                text == prism_studio_core::ops::MATERIAL_TEMPLATE,
                "the new material is the template",
            );
            let cat = disk(&root, "assets/catalog.ron");
            r.ok(
                cat.contains("materials/granite.mat.ron") && cat.contains("kind: Material"),
                "the catalog has a line for it",
            );
            r.ok(
                rows(w).contains(&"materials/granite.mat.ron".to_string()),
                "the browser lists it",
            );
        });
    }
    // A bad name is refused in the prompt, which stays.
    p.act(2, "New folder with a bad name", |w, _| {
        acmd(w, AssetCmd::NewFolder)
    });
    name_prompt(p, "a/b");
    p.act(1, "submit", |w, _| acmd(w, AssetCmd::EntrySubmit));
    p.act(6, "the prompt says why", |w, r| {
        r.ok(
            studio(w)
                .browser
                .entry
                .as_ref()
                .is_some_and(|e| e.error.is_some())
                && matches!(studio(w).prompts.front(), Some(Prompt::Name)),
            "a name with a slash is refused and the prompt stays with the reason",
        );
        acmd(w, AssetCmd::CancelPrompt);
    });

    // Rename a texture that two materials use, with the document of one of them open.
    p.act(2, "open the referrer", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: MAT.into(),
            line: None,
        });
        acmd(w, AssetCmd::Reveal("textures/moss.png".into()));
    });
    p.act(8, "select the texture, F2", |w, r| {
        r.ok(
            studio(w).browser.single() == Some("textures/moss.png"),
            "the texture is selected",
        );
        chord(w, &[], KeyCode::F2, true);
    });
    p.act(1, "release F2", |w, _| chord(w, &[], KeyCode::F2, false));
    p.until("the rename prompt", 10, |w| {
        matches!(studio(w).prompts.front(), Some(Prompt::Name))
    });
    p.act(2, "the stem is offered, the extension stays", |w, r| {
        let e = studio(w).browser.entry.clone();
        r.ok(
            e.as_ref().is_some_and(|e| {
                e.text == "moss"
                    && matches!(&e.action, NameAction::Rename { ext, .. } if ext == ".png")
            }),
            format!("the prompt offers the stem and keeps .png ({e:?})"),
        );
        acmd(w, AssetCmd::EntryText("lichen".into()));
    });
    p.keys(&[], KeyCode::Enter, 2);
    {
        let root = root.clone();
        p.act(10, "renamed", move |w, r| {
            r.ok(
                on_disk(&root, "textures/lichen.png") && !on_disk(&root, "textures/moss.png"),
                "the texture is renamed on disk",
            );
            let rock = disk(&root, MAT);
            r.ok(
                rock.contains("\"textures/lichen.png\"") && !rock.contains("moss.png"),
                "the material that used it points at the new name",
            );
            r.ok(
                rock.lines().count() == ROCK_AFTER_EDITS.lines().count()
                    && prism_doc::diff_lines(ROCK_AFTER_EDITS, &rock) == (1, 1),
                format!(
                    "and exactly one line of its file changed ({:?})",
                    prism_doc::diff_lines(ROCK_AFTER_EDITS, &rock)
                ),
            );
            let mossy = disk(&root, MOSSY);
            r.ok(
                mossy.contains("textures/lichen.png")
                    && mossy.contains("\"materials/rock.mat.ron\""),
                "the second referrer too, and its other reference is untouched",
            );
            r.ok(
                doc_text(w, MAT).contains("textures/lichen.png")
                    && !session(w).docs().get(MAT).unwrap().is_dirty(),
                "the open document of the material followed, clean",
            );
            let cat = disk(&root, "assets/catalog.ron");
            r.ok(
                cat.contains("textures/lichen.png") && !cat.contains("textures/moss.png"),
                "the catalog line follows the rename",
            );
            r.ok(
                studio(w).browser.single() == Some("textures/lichen.png"),
                "the renamed asset stays selected",
            );
        });
    }
    // The watcher's echo of the Studio's own write is not news.
    pause(p, "the watcher's echo", 1.8);
    p.act(2, "no external change was reported", |w, r| {
        r.ok(
            studio(w).prompts.is_empty(),
            "the Studio's own rename raised no \"changed on disk\" prompt",
        );
        r.ok(
            session(w)
                .docs()
                .get(MAT)
                .is_some_and(|d| d.external().is_none()),
            "and the open document has no external change",
        );
    });
    // One undo takes back the whole group (Cmd+Z on the Assets page).
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    {
        let root = root.clone();
        p.act(10, "undone", move |w, r| {
            r.ok(
                on_disk(&root, "textures/moss.png") && !on_disk(&root, "textures/lichen.png"),
                "Cmd+Z on the Assets page takes the rename back",
            );
            r.ok(
                disk(&root, MAT).contains("textures/moss.png")
                    && disk(&root, MOSSY).contains("textures/moss.png"),
                "both referrers are back, together with the file",
            );
            r.ok(
                doc_text(w, MAT).contains("textures/moss.png"),
                "the open document follows the undo",
            );
            r.ok(
                session(w).project_undo().can_redo(),
                "the group can be redone",
            );
        });
    }
    p.keys(&[COMMAND, KeyCode::ShiftLeft], KeyCode::KeyZ, 2);
    {
        let root = root.clone();
        p.act(10, "redone", move |_, r| {
            r.ok(
                on_disk(&root, "textures/lichen.png") && disk(&root, MAT).contains("lichen"),
                "Cmd+Shift+Z does the whole group again",
            );
        });
    }
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    p.act(8, "back to moss for the rest", |w, _| {
        acmd(w, AssetCmd::Reveal("textures/moss.png".into()));
    });

    // Delete a referenced texture: the prompt lists who uses it.
    p.act(8, "Delete", |w, r| {
        r.ok(
            studio(w).browser.single() == Some("textures/moss.png"),
            "the texture is selected again",
        );
        chord(w, &[], KeyCode::Delete, true);
    });
    p.act(1, "release", |w, _| chord(w, &[], KeyCode::Delete, false));
    p.until("the delete prompt", 10, |w| {
        matches!(studio(w).prompts.front(), Some(Prompt::DeleteAssets))
    });
    p.act(8, "the users are listed", |w, r| {
        let users: Vec<String> = match &studio(w).browser.confirm {
            Some(Confirm::Delete(plan)) => plan.referrers().into_iter().map(|u| u.path).collect(),
            _ => Vec::new(),
        };
        r.ok(
            users == ["materials/mossy.mat.ron", "materials/rock.mat.ron"],
            format!("deleting a used asset asks first and knows who uses it ({users:?})"),
        );
        r.ok(
            probe::any_text(w, "materials/rock.mat.ron") && probe::any_text(w, "Delete anyway"),
            "the prompt shows them and offers Delete anyway",
        );
    });
    p.shot(shots, "delete_prompt");
    p.act(2, "Cancel", |w, _| acmd(w, AssetCmd::CancelPrompt));
    {
        let root = root.clone();
        p.act(6, "cancelled", move |w, r| {
            r.ok(
                on_disk(&root, "textures/moss.png") && studio(w).prompts.is_empty(),
                "Cancel leaves everything as it was",
            );
        });
    }
    p.act(2, "Delete again, confirm", |w, _| acmd(w, AssetCmd::Delete));
    p.until("the delete prompt", 10, |w| {
        matches!(studio(w).prompts.front(), Some(Prompt::DeleteAssets))
    });
    p.act(2, "Delete anyway", |w, _| acmd(w, AssetCmd::ConfirmDelete));
    {
        let root = root.clone();
        p.act(10, "deleted", move |w, r| {
            r.ok(
                !on_disk(&root, "textures/moss.png"),
                "the texture is gone from the asset folder",
            );
            let trash = fs::read_dir(root.join(".prism/trash"))
                .map(|d| d.count())
                .unwrap_or(0);
            r.ok(
                trash == 1,
                format!("it is in .prism/trash ({trash} entries)"),
            );
            r.ok(
                session(w).with_library(|l| l.index().dangling().len()) == Some(2),
                "the two references now dangle, and the index says so",
            );
        });
    }
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    {
        let root = root.clone();
        p.act(10, "undelete", move |_, r| {
            r.ok(
                on_disk(&root, "textures/moss.png"),
                "Cmd+Z brings the deleted texture back",
            );
        });
    }
    p.act(4, "select the unused icon", |w, _| {
        acmd(w, AssetCmd::Reveal("textures/ui/icon.png".into()));
    });
    p.act(8, "Delete the icon", |w, _| acmd(w, AssetCmd::Delete));
    {
        let root = root.clone();
        p.act(10, "icon deleted", move |w, r| {
            r.ok(
                !on_disk(&root, "textures/ui/icon.png") && studio(w).prompts.is_empty(),
                "an asset nothing uses goes to the trash with no question",
            );
        });
    }
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    p.act(8, "icon back", |_, _| {});

    // The dependency view: Details shows the selected asset (the Assets panel has no strip).
    p.act(2, "Details in the zone", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.properties".into(),
        )));
    });
    p.until("the Details page", 10, |w| page_ready(w, pages::DETAILS));
    p.act(2, "select the rock material", |w, _| {
        acmd(w, AssetCmd::Reveal("materials/rock.mat.ron".into()));
    });
    p.act(10, "uses and used by", |w, r| {
        let links = probe::links(w);
        r.ok(
            links == ["textures/moss.png", "materials/mossy.mat.ron"],
            format!("the details link what it uses and what uses it ({links:?})"),
        );
        let texts = probe::detail_texts(w);
        r.ok(
            texts.iter().any(|t| t == "Uses") && texts.iter().any(|t| t == "Used by"),
            "with Uses and Used by sections",
        );
    });
    p.shot(shots, "dependency_view");
    p.act(2, "click a link", |w, _| {
        acmd(w, AssetCmd::Reveal("materials/mossy.mat.ron".into()));
    });
    p.act(10, "a link selects", |w, r| {
        r.ok(
            studio(w).browser.single() == Some("materials/mossy.mat.ron"),
            "a click on a link selects that asset",
        );
    });

    // Import settings of a texture.
    p.act(2, "select the texture", |w, _| {
        acmd(w, AssetCmd::Reveal("textures/moss.png".into()))
    });
    p.act(10, "flip sRGB", |w, r| {
        r.ok(
            probe::set_srgb(w, false),
            "the details have the sRGB switch",
        );
    });
    {
        let root = root.clone();
        p.act(10, "the .meta", move |w, r| {
            let meta = disk(&root, "assets/textures/moss.png.meta");
            r.ok(
                meta.contains("is_srgb: false,")
                    && meta.contains("bevy_image::image_loader::ImageLoader"),
                "turning sRGB off wrote Bevy's .meta, created from the loader's defaults",
            );
            r.ok(
                session(w).project_undo().undo_label() == Some("Set sRGB off of moss.png"),
                "the edit is a group on the project stack",
            );
            r.ok(
                session(w)
                    .texture_import("textures/moss.png")
                    .is_ok_and(|t| !t.srgb && t.exists),
                "and reads back",
            );
        });
    }
    p.shot(shots, "import_settings");
    // The project's stack answers when the Assets panel has the focus.
    p.act(2, "focus the Assets panel", |w, _| {
        w.resource_mut::<crate::dock::DockState>().focused = Some(pages::ASSETS.id().to_string());
    });
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    {
        let root = root.clone();
        p.act(10, "meta undone", move |_, r| {
            r.ok(
                !root.join("assets/textures/moss.png.meta").exists(),
                "undo removes the .meta it created",
            );
        });
    }

    // Drag and drop: the drop on a folder moves.
    p.act(2, "drag the icon onto a folder", |w, r| {
        r.ok(
            probe::drop_target(w, "materials").is_some(),
            "a folder row of the tree is a drop target",
        );
        w.resource_mut::<Studio>().browser.drag = Some(vec!["textures/ui/icon.png".to_string()]);
        let cmd = crate::assets_ui::drop_command(w.resource::<Studio>(), "materials");
        r.ok(
            matches!(&cmd, Some(StudioCommand::Assets(AssetCmd::Move { dir, .. })) if dir == "materials"),
            "dropping on a folder is a move into it",
        );
        if let Some(c) = cmd {
            w.write_message(c);
        }
        w.resource_mut::<Studio>().browser.drag = None;
    });
    {
        let root = root.clone();
        p.act(10, "moved", move |w, r| {
            r.ok(
                on_disk(&root, "materials/icon.png") && !on_disk(&root, "textures/ui/icon.png"),
                "the dragged asset moved into the folder",
            );
            r.ok(
                session(w).project_undo().undo_label() == Some("Move icon.png to materials"),
                "as one group",
            );
        });
    }
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    p.act(8, "icon back", |_, _| {});

    // Opening: a document from the browser.
    p.act(2, "open the mossy material", |w, _| {
        acmd(w, AssetCmd::Open("materials/mossy.mat.ron".into()));
    });
    p.act(8, "opened", |w, r| {
        r.ok(
            session(w).docs().get(MOSSY).is_some() && session(w).docs().active() == Some(MOSSY),
            "opening an asset from the browser opens it as a document",
        );
    });
    pause(p, "the watcher's echo of the undos", 1.5);
    p.act(2, "still nothing external", |w, r| {
        r.ok(
            studio(w).prompts.is_empty(),
            "no \"changed on disk\" prompt after the whole session of Studio-made changes",
        );
        r.ok(
            session(w).docs().iter().all(|d| d.external().is_none()),
            "and no document has an external change",
        );
        let (shown, pool) = probe::content_cells(w);
        r.ok(
            pool < 120 && shown <= pool,
            format!(
                "the content costs a pool of cells, not a row per asset ({shown} shown, {pool} in the pool)"
            ),
        );
    });
}

/// Focus mode on, whatever it was: the viewport and the editors get the whole window (a tiled or
/// small check window leaves the default layout's document column too narrow for a panel).
fn focus_on(w: &mut World) {
    if !w.resource::<crate::dock::DockState>().layout.focus {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::FocusMode));
    }
}

fn scmd(w: &mut World, c: crate::scene_model::SceneCmd) {
    w.write_message(StudioCommand::Scene(c));
}

fn scene_text(w: &World) -> String {
    let rel = studio(w).scene.current.clone().unwrap_or_default();
    doc_text(w, &rel)
}

fn spawned(w: &mut World) -> usize {
    w.query::<&prism_scene::spawn::SceneEntityId>()
        .iter(w)
        .count()
}

#[derive(Resource)]
struct UndoSteps(usize);

fn select(w: &mut World, id: &str) {
    scmd(
        w,
        crate::scene_model::SceneCmd::Select {
            id: id.into(),
            extend: false,
            range: false,
        },
    );
}

fn create(w: &mut World, preset: crate::scene_model::Preset, parent: Option<&str>) {
    scmd(
        w,
        crate::scene_model::SceneCmd::Create {
            preset,
            parent: parent.map(Into::into),
        },
    );
}

/// The scene model: a new scene from the browser, entities made, renamed, moved, hidden and locked,
/// components added, edited and removed in Details, all undone from the document's own stack, and
/// the world spawned from the text.
fn s4(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    use crate::scene_model::{Preset, SceneCmd};
    const CS: &[KeyCode] = &[KeyCode::ControlLeft, KeyCode::ShiftLeft];
    let root = root.to_path_buf();

    // A new scene from the asset browser (bead .57).
    p.act(2, "away from the page", |w, _| {
        w.write_message(InspectorUiCommand::Show(Panel::Materials));
    });
    p.until("the Materials page", 10, |w| {
        page_ready(w, Panel::Materials)
    });
    p.keys(CS, KeyCode::KeyA, 2);
    p.until("the Assets page", 10, |w| page_ready(w, pages::ASSETS));
    p.act(2, "New scene", |w, _| {
        acmd(w, AssetCmd::GoTo(String::new()));
        acmd(w, AssetCmd::NewScene);
    });
    name_prompt(p, "hall");
    p.keys(&[], KeyCode::Enter, 2);
    {
        let root = root.clone();
        p.act(8, "the scene file", move |_, r| {
            let text = disk(&root, "assets/hall.scene.ron");
            r.ok(
                prism_scene::format::read(&text)
                    .is_ok_and(|s| s.name == "hall" && s.entities.is_empty()),
                "+ Scene writes an empty level named after the file",
            );
            let cat = disk(&root, "assets/catalog.ron");
            r.ok(
                cat.contains("hall.scene.ron") && cat.contains("kind: Scene"),
                "and tracks it in the catalog",
            );
        });
    }
    p.act(2, "open it", |w, _| {
        acmd(w, AssetCmd::Open("hall.scene.ron".into()));
    });
    p.keys(CS, KeyCode::KeyH, 2);
    p.until("the Hierarchy page", 10, |w| {
        page_ready(w, pages::HIERARCHY)
            && studio(w).scene.current.as_deref() == Some("assets/hall.scene.ron")
    });
    p.act(4, "the Hierarchy shows the scene", |w, r| {
        r.ok(
            studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| s.entities.is_empty()),
            "the Hierarchy shows the open scene (empty)",
        );
        create(w, Preset::Empty, None);
        // the scene menu / context menu action: the open scene becomes the main scene
        acmd(w, AssetCmd::SetMainScene(None));
    });
    {
        let root = root.clone();
        p.act(4, "the main scene", move |w, r| {
            r.ok(
                studio(w)
                    .session()
                    .is_some_and(|s| s.main_scene() == Some("hall.scene.ron")),
                "Set as main scene names the open scene",
            );
            r.ok(
                disk(&root, "Prism.toml").contains("startup_scene = \"hall.scene.ron\""),
                "and writes project.startup_scene into Prism.toml",
            );
            r.ok(
                crate::menu::tree(&[], &[])
                    .iter()
                    .filter(|m| m.title == "Scene")
                    .flat_map(|m| m.items.iter())
                    .any(|n| matches!(n, crate::menu::Node::Item(e) if e.id == "scene.set_main")),
                "the Scene menu has Set as Main Scene",
            );
        });
    }
    // A small scene with commands: a room with a cube and a lamp; a sun; a camera.
    p.act(3, "rename the room", |w, _| {
        scmd(
            w,
            SceneCmd::Rename {
                id: "empty".into(),
                name: "Room".into(),
            },
        );
    });
    p.act(3, "a cube under the room", |w, _| {
        create(w, Preset::Cube, Some("empty"));
    });
    p.act(3, "a lamp under the room", |w, _| {
        create(w, Preset::PointLight, Some("empty"));
    });
    p.act(3, "a sun", |w, _| create(w, Preset::DirectionalLight, None));
    p.act(3, "a camera", |w, _| create(w, Preset::Camera, None));
    p.act(6, "the tree", |w, r| {
        let n = spawned(w);
        let cams: Vec<bool> = w
            .query::<(&prism_scene::spawn::SceneEntityId, &Camera)>()
            .iter(w)
            .map(|(_, c)| c.is_active)
            .collect();
        let s = studio(w);
        let sc = s.scene.scene.as_ref().expect("a scene");
        r.ok(
            sc.entities.len() == 5,
            format!("five entities were made ({})", sc.entities.len()),
        );
        r.ok(
            sc.get("cube")
                .is_some_and(|e| e.parent.as_deref() == Some("empty"))
                && sc
                    .get("lamp")
                    .is_some_and(|e| e.parent.as_deref() == Some("empty")),
            "the cube and the lamp are the room's children",
        );
        r.ok(
            sc.get("empty").is_some_and(|e| e.name == "Room"),
            "a rename changes the name and never the id",
        );
        r.ok(s.scene.rows.len() == 5, "the tree has a row per entity");
        r.ok(
            s.scene.spawn.problems.is_empty()
                && s.scene
                    .scene
                    .as_ref()
                    .is_some_and(|x| x.problems.is_empty()),
            format!(
                "the scene has no problem ({:?} {:?})",
                s.scene.spawn.problems,
                s.scene.scene.as_ref().map(|x| &x.problems)
            ),
        );
        r.ok(
            n == 5,
            format!("the world has the five entities spawned from the document ({n})"),
        );
        r.ok(
            cams == [false],
            format!("the scene's camera is inactive in the Edit World ({cams:?})"),
        );
    });
    // Select the lamp: Details shows its components from the registry's schema.
    p.act(3, "select the lamp", |w, _| {
        // Details is a page of the right dock now: show it
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.properties".into(),
        )));
        // the zone's Details answers Cmd+Z with the document's history, not Assets'
        w.resource_mut::<crate::dock::DockState>().focused = None;
        select(w, "lamp");
    });
    p.until("the Details page", 10, |w| page_ready(w, pages::DETAILS));
    p.act(8, "Details of the lamp", |w, r| {
        let fields = w.query::<&crate::details_ui::SceneField>().iter(w).count();
        r.ok(
            fields > 4,
            format!("Details has controls for the lamp's PointLight ({fields})"),
        );
        let labels: Vec<String> = w.query::<&Text>().iter(w).map(|t| t.0.clone()).collect();
        let at = |n: &str| labels.iter().position(|l| l == n);
        r.ok(
            at("Color").is_some() && at("Color") < at("Intensity") && at("Intensity") < at("Range"),
            "the fields come in declaration order, with the names people read",
        );
    });
    p.shot(shots, "hierarchy_details");
    // Edit a field: one line of the file.
    p.act(3, "edit the lamp's intensity", |w, _| {
        scmd(
            w,
            SceneCmd::SetField {
                id: "lamp".into(),
                ty: "PointLight".into(),
                path: vec!["intensity".into()],
                value: prism_scene::Value::Float(1234.0),
                gesture: None,
            },
        );
    });
    p.act(6, "the edit", |w, r| {
        let t = scene_text(w);
        r.ok(
            t.contains("intensity: 1234.0"),
            "the edit is one line: `intensity: 1234.0`",
        );
        let lamp = w
            .query::<(&prism_scene::spawn::SceneEntityId, &bevy::light::PointLight)>()
            .iter(w)
            .find(|(i, _)| i.0 == "lamp")
            .map(|(_, l)| l.intensity);
        r.ok(
            lamp == Some(1234.0),
            format!("and the spawned light follows the document ({lamp:?})"),
        );
    });
    // Hide, lock, reparent, add and remove a component.
    p.act(3, "hide and lock", |w, _| {
        scmd(
            w,
            SceneCmd::SetHidden {
                id: "cube".into(),
                hidden: true,
            },
        );
        scmd(
            w,
            SceneCmd::SetLocked {
                id: "cube".into(),
                locked: true,
            },
        );
    });
    p.act(3, "reparent by a drop", |w, _| {
        // What a drag of the sun onto the room does (a real pointer drag cannot be synthesised).
        w.resource_mut::<Studio>().scene.drag = Some("sun".into());
        let cmds = crate::scene_ui::drop_commands(w.resource::<Studio>(), Some("empty"));
        for c in cmds {
            w.write_message(c);
        }
        w.resource_mut::<Studio>().scene.drag = None;
    });
    p.act(3, "add and remove components", |w, _| {
        select(w, "cube");
        scmd(
            w,
            SceneCmd::AddComponent {
                ty: "Name".into(),
                value: prism_scene::Value::str("crate"),
            },
        );
        scmd(w, SceneCmd::RemoveComponent("PrimitiveMesh".into()));
    });
    p.act(6, "the structure", |w, r| {
        let n_addable = crate::details_ui::addable(w, &[]).len();
        let s = studio(w);
        let sc = s.scene.scene.as_ref().expect("a scene");
        let cube = sc.get("cube").expect("the cube");
        r.ok(
            cube.is_hidden() && cube.locked,
            "hidden and locked are in the document",
        );
        r.ok(
            sc.get("sun")
                .is_some_and(|e| e.parent.as_deref() == Some("empty")),
            "a drop made the sun a child of the room",
        );
        r.ok(
            cube.component("Name").is_some() && cube.component("PrimitiveMesh").is_none(),
            "a component was added and another removed",
        );
        r.ok(
            n_addable > 20,
            format!("the Add menu offers the components of the registry ({n_addable})"),
        );
    });
    p.shot(shots, "hierarchy_tree");
    // Everything is on the document's undo stack: undo each step back to the empty scene.
    p.act(3, "undo everything", |w, _| {
        let rel = studio(w).scene.current.clone().expect("a scene");
        let mut steps = 0;
        {
            let mut studio = w.resource_mut::<Studio>();
            let s = studio
                .bypass_change_detection()
                .session
                .as_mut()
                .expect("a session");
            let doc = s.docs_mut().get_mut(&rel).expect("the document");
            while doc.undo() {
                steps += 1;
            }
        }
        w.insert_resource(UndoSteps(steps));
        w.resource_mut::<Studio>().set_changed();
    });
    p.act(6, "back to empty", |w, r| {
        let steps = w.resource::<UndoSteps>().0;
        let n = spawned(w);
        r.ok(
            steps >= 10,
            format!("every operation was an undo step ({steps})"),
        );
        let sc = studio(w).scene.scene.as_ref().expect("a scene");
        r.ok(
            sc.entities.is_empty(),
            "undoing them all gives the empty scene back",
        );
        r.ok(
            n == 0,
            format!("and the world follows: nothing spawned ({n})"),
        );
    });
    // Redo one step with the key, on a Studio page.
    p.keys(&[KeyCode::ShiftLeft, COMMAND], KeyCode::KeyZ, 3);
    p.act(6, "redo with the key", |w, r| {
        let n = studio(w)
            .scene
            .scene
            .as_ref()
            .map_or(0, |s| s.entities.len());
        r.ok(
            n == 1,
            format!("Cmd+Shift+Z redoes the first step ({n} entity)"),
        );
    });
    // A delete takes the children, and one undo brings the subtree back.
    p.act(3, "build a tree", |w, _| {
        select(w, "empty");
        create(w, Preset::Cube, None);
        create(w, Preset::Sphere, Some("cube"));
    });
    p.act(3, "delete the cube and its child", |w, _| {
        select(w, "cube");
        scmd(w, SceneCmd::Delete);
    });
    p.act(5, "deleted with its children", |w, r| {
        let sc = studio(w).scene.scene.as_ref().expect("a scene");
        r.ok(
            sc.entities.len() == 1,
            "Delete takes the entity and what is under it",
        );
    });
    p.act(
        1,
        "no text field holds the focus (a new row starts in rename)",
        |w, _| {
            w.resource_mut::<bevy::input_focus::InputFocus>().clear();
        },
    );
    p.keys(&[COMMAND], KeyCode::KeyZ, 3);
    p.act(6, "one undo", |w, r| {
        let sc = studio(w).scene.scene.as_ref().expect("a scene");
        r.ok(
            sc.entities.len() == 3,
            "one Cmd+Z brings both back (one undo step)",
        );
    });
    // Save: the file is a valid scene, with the comment of the template.
    p.keys(&[COMMAND], KeyCode::KeyS, 3);
    {
        let root = root.clone();
        p.act(8, "saved", move |_, r| {
            let text = disk(&root, "assets/hall.scene.ron");
            r.ok(
                text.starts_with("// A scene:") && prism_scene::format::read(&text).is_ok(),
                "Save writes a scene the format reads back, with the template's comment kept",
            );
        });
    }
    p.act(2, "the final picture", |w, _| select(w, "empty"));
    p.shot(shots, "hierarchy_final");
}

// ---- the program ------------------------------------------------------------------------------

/// The frame count when the first dialog started.
#[derive(Resource)]
struct FramesAtDialog(u64);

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

    // ---- 1b. Open… and New… from the hub, through the dialog seam ------------------------------
    // The fake dialog is asked from the IO pool and answers after 1.5 s; meanwhile the window must
    // keep drawing, say what it waits for, and not offer a second dialog.
    let new_dir = root
        .parent()
        .map(|d| d.join("fresh_game"))
        .unwrap_or_else(|| PathBuf::from("fresh_game"));
    {
        let (root, new_dir) = (root.clone(), new_dir.clone());
        p.act(2, "hub: Open… (fake dialog)", move |w, _| {
            let (root, new_dir) = (root.clone(), new_dir.clone());
            w.resource_mut::<Studio>().dialogs = DialogBackend::new(move |kind| {
                let answer = match kind {
                    DialogKind::OpenProject => root.clone(),
                    DialogKind::NewProject => new_dir.clone(),
                };
                Box::pin(async move {
                    std::thread::sleep(Duration::from_millis(1500));
                    Some(answer)
                })
            });
            w.write_message(StudioCommand::OpenProjectDialog);
            w.insert_resource(FramesAtDialog(FRAMES.load(Ordering::Relaxed)));
        });
    }
    p.act(12, "hub: waiting for the dialog", |w, r| {
        let s = studio(w);
        r.ok(
            s.busy() && !s.is_open(),
            "Open… starts a dialog and the hub is busy, not frozen",
        );
        let text = crate::hub::busy_text(s).unwrap_or_default();
        r.ok(
            text.contains("file dialog"),
            format!("the hub says what it waits for: \"{text}\""),
        );
        let disabled = w
            .query_filtered::<&crate::ui::StudioButton, With<bevy::ui::InteractionDisabled>>()
            .iter(w)
            .filter(|b| {
                matches!(
                    b.0,
                    StudioCommand::OpenProjectDialog | StudioCommand::NewProjectDialog
                )
            })
            .count();
        r.ok(
            disabled == 2,
            format!("Open… and New… are off while the dialog is open ({disabled} of 2)"),
        );
        let since = FRAMES.load(Ordering::Relaxed) - w.resource::<FramesAtDialog>().0;
        r.ok(
            since >= 10,
            format!("the window kept drawing while the dialog was open ({since} frames)"),
        );
    });
    p.shot(&shots, "hub_waiting");
    p.until("the project opens from the dialog's answer", 60, |w| {
        studio(w).is_open() && page_ready(w, pages::ASSETS)
    });
    p.act(4, "hub: opened by the dialog", |w, r| {
        let s = studio(w);
        r.ok(
            s.session().is_some_and(|s| s.name() == "demo") && !s.busy(),
            "the project the dialog picked is open and the hub is free",
        );
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
    {
        let (new_dir, before) = (new_dir.clone(), new_dir.clone());
        p.act(4, "hub: New… (fake dialog)", move |w, r| {
            r.ok(!before.exists(), "the new project does not exist yet");
            w.write_message(StudioCommand::NewProjectDialog);
        });
        p.act(8, "hub: waiting for the New dialog", |w, r| {
            let s = studio(w);
            r.ok(
                s.busy() && !s.is_open(),
                "New… starts a dialog and the hub is busy, not frozen",
            );
        });
        p.until("the new project is created and open", 60, |w| {
            studio(w).is_open() && page_ready(w, pages::ASSETS)
        });
        p.act(4, "hub: created by the dialog", move |w, r| {
            let s = studio(w);
            r.ok(
                s.session().is_some_and(|s| s.name() == "fresh_game"),
                "the project New… created is open",
            );
            r.ok(
                new_dir.join("Prism.toml").is_file() && new_dir.join("Cargo.toml").is_file(),
                "its Prism.toml and Cargo.toml were written",
            );
            w.write_message(StudioCommand::CloseProject);
        });
    }
    p.until("back at the hub again", 20, |w| !studio(w).is_open());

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
            "the shell has one hidden page (the zone is gone: Properties and Document are dock panels)",
        );
        r.ok(
            pages::DOCK_PANELS.iter().all(|p| !registry.has_page(*p)),
            "Hierarchy, Assets, Build and Console are panels of the dock tree, not pages of the zone",
        );
    });

    // PRISM_STUDIO_CHECK_ONLY=dock: the shell frame's steps alone (SH1).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("dock") {
        dock::sh1(&mut p, &shots, &root);
        p.palette("Close project", "studio.close_project", |w, r| {
            r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        });
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=fields: the shared field widgets and the Studio's toasts and top bar
    // (UX2a), on a copy of the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("fields") {
        fields::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=sound: the sound editor (S9), on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("sound") {
        sound::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=market: the Mercado panel (Pavio M5 A), on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("market") {
        market::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=edit2d: the 2D edit mode (chrome, sprite outline, drag, save, undo).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("edit2d") {
        edit2d::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=ux2a: the pictures of the UX2a screens, on a copy of Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("ux2a") {
        ux2a::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=menus: the menus of Pavio (title, pause, settings, died) in the UI editor, on a copy of the game's documents.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("menus") {
        menus::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=codex: the rules of prism.codex (Pavio M6 C), on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("codex") {
        codex::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=secrets: the Segredos panel (Pavio M6 B), on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("secrets") {
        secrets::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=residents: the Moradores panel and the rules of prism.residents (Pavio V3), on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("residents") {
        residents::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=trama: the Trama panel and the rules of prism.trama (Pavio V7), on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("trama") {
        trama::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=walkmap: the rules of prism.walkmap (Pavio V3): obstacles, sliding, routes, scene objects.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("walkmap") {
        walkmap::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=layout2: the default layout, the Assets toolbar, narrow windows and
    // tab overflow (UX1b), on a copy of Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("layout2") {
        layout2::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=gamepreview: the Game tab's preview while no game runs (UX1c), on a copy
    // of Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("gamepreview") {
        gamepreview::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=problems: the Problems panel (UX1c), on a copy of Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("problems") {
        problems::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=review1c: the pictures of the UX1c screen review, Volley playing.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("review1c") {
        review1c::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i2: the I2 steps that need no Volley build, alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i2") {
        i2::tools(&mut p, &shots, &root);
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i2::play(&mut p, &shots, &tmp);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=play: Play and the link, and play mode (S7, PM1) alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("play") {
        play::s7(&mut p, &shots, &root);
        p.palette("Close project", "studio.close_project", |w, r| {
            r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        });
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=stage: the viewport toolbar and the Game tab alone (SH3).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("stage") {
        let scenes = root.clone();
        p.act(2, "write the scenes", move |_, _| {
            for (rel, text) in viewport::fixtures() {
                let _ = fs::write(scenes.join(rel), text);
            }
        });
        p.act(2, "open the stage", |w, _| {
            w.write_message(StudioCommand::OpenDocument {
                rel: viewport::STAGE.into(),
                line: None,
            });
        });
        sh3::run(&mut p);
        p.palette("Close project", "studio.close_project", |w, r| {
            r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        });
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=details: Details II (D1) alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("details") {
        d1::run(&mut p, &root);
        p.palette("Close project", "studio.close_project", |w, r| {
            r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        });
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i3: the real-input checks of I3 (script editing, a click in the
    // Hierarchy) alone, on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i3") {
        i3::run(&mut p, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i3volley: the script editing of I3 on a copy of Volley (its own
    // ship.gobo) alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i3volley") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        i3::on_volley(&mut p);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i4: the code editor on a copy of Volley (its scripts and a shader).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i4") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        i4::on_volley(&mut p, &shots);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=ui: the visual UI editor (U2) alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("ui") {
        ui::run(&mut p, &shots, &root);
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        ui::on_volley(
            &mut p,
            &shots,
            std::env::var_os("PRISM_STUDIO_UI_OUT").map(PathBuf::from),
        );
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=input: the input editor (U3): the new-map flow on the fixture project,
    // then everything else on a copy of Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("input") {
        input::run(&mut p, &shots, &root);
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        input::on_volley(
            &mut p,
            &shots,
            std::env::var_os("PRISM_STUDIO_INPUT_OUT").map(PathBuf::from),
        );
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=history: S10, the project timeline, History, autosave and recovery,
    // file history and the undo audit, on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("history") {
        history::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=k1: packages, the local registry and the Marketplace (K1), on the
    // fixture project with a registry of its own.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("k1") {
        k1::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=k2fix: the K2 tool-teardown fix, with real clicks.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("k2fix") {
        k2fix::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=k2fixvolley: the dungeon's pkg:// materials, on a copy of Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("k2fixvolley") {
        k2fixvolley::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=viewport: the scene model (S4) and the viewport (S5) alone, with the
    // side docks closed as the full run has them.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("viewport") {
        s4(&mut p, &shots, &root);
        p.act(
            3,
            "hide the left and bottom docks for the viewport",
            |w, _| {
                for d in [
                    prism_studio_core::dock::Dock::Left,
                    prism_studio_core::dock::Dock::Bottom,
                ] {
                    w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Toggle(d)));
                }
            },
        );
        viewport::s5(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=prefabs: the prefab asset type (F2): New Prefab, Make prefab from
    // selection, Prefab mode, drag a prefab / a scene, Used by.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("prefabs") {
        prefabs::run(&mut p, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=welcome: the Welcome screen, the samples and the tour (S17).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("welcome") {
        // (the tour frames the side docks: a window under about 700 px folds them away)
        vpbar::resize(&mut p, "welcome", 1440.0, 900.0, false);
        welcome::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=templates: each template is created, checked and played (S17).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("templates") {
        templates_check::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=export: Build & Export (S14): a template exported, launched standalone, cancelled.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("export") {
        export_check::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=pkgassets: a package's assets copied into assets/packages/<id>/, tracked in
    // the catalog; install, update (an edit survives), uninstall (the project is clean), undo.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("pkgassets") {
        pkgassets::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=vpbar: the viewport's controls (UX1a).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("vpbar") {
        vpbar::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=k5: the first-party packages (K5): array tool, dungeon, materials, tile map.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("k5") {
        k5::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=k4: the Rapier package's editor side (K4).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("k4") {
        k4::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=k3: runtime packages (K3), on a copy of Volley built for real.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("k3") {
        k3::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=k2: editor extensions (K2), on the fixture project with a registry of
    // its own.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("k2") {
        k2::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i5: the previews and thumbnails of every kind on the fixture project.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i5") {
        i5::run(&mut p, &shots, &root);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i6: the reference fields on the fixture project, then the Gobo exports
    // on a copy of Volley (its Formation and Ship behaviours).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i6") {
        i6::run(&mut p, &shots, &root);
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        i6::on_volley(&mut p, &shots);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=refclick: real pointer clicks on the reference field's buttons on a
    // copy of Volley (the Director's `waves`), and on the other controls of Properties.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("refclick") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        i6::real_clicks(&mut p, &shots);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i7: the shell layout, the input tree, Used by and the graph editor on
    // a copy of Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i7") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        i7::on_volley(&mut p, &shots);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i8: the Console's list, the Profiler and the graph tab on a copy of
    // Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i8") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i3::open_volley(&mut p, &tmp);
        i8::on_volley(&mut p, &shots);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i3play: Play on a copy of Volley, with a script edited while the game
    // runs (needs the built Volley with the studio feature).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i3play") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i2::play(&mut p, &shots, &tmp);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=script: the script editor and script integration (S11, S12) alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("script") {
        s11::run(&mut p, &root);
        s12::run(&mut p, &root);
        i3::run(&mut p, &root);
        p.palette("Close project", "studio.close_project", |w, r| {
            r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        });
        p.act(8, "done", |_, _| {});
        return p.0;
    }
    // PRISM_STUDIO_CHECK_ONLY=hierarchy: Hierarchy II and typed drag and drop (H1) alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("hierarchy") {
        // (a window under 960 px folds the Hierarchy away: the rows are clicked on a wide one)
        vpbar::resize(&mut p, "hierarchy", 1440.0, 900.0, false);
        h1::run(&mut p, &root);
        p.palette("Close project", "studio.close_project", |w, r| {
            r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        });
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=hosted: the hosted panels' steps alone, to work on them.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("hosted") {
        hosted::s6(&mut p, &shots, &root);
        p.palette("Close project", "studio.close_project", |w, r| {
            r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        });
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=embed: the embedded Game view (S13) alone, with the built Volley.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("embed") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        s13::run(&mut p, &shots, &tmp);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=embedfps: the embedded game's speed against the standalone one (I9).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("embedfps") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        perf::run(&mut p, &shots, &tmp);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=i1: play mode against the real Volley (I1) alone.
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("i1") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        i1::run(&mut p, &shots, &tmp);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=volleydocs: the Volley project's scenario without its Play steps (those
    // need a screen that is not locked).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("volleydocs") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        volley::run(&mut p, &shots, &tmp);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // PRISM_STUDIO_CHECK_ONLY=volley: the Volley project's scenario alone (it opens its own project).
    if std::env::var("PRISM_STUDIO_CHECK_ONLY").as_deref() == Ok("volley") {
        p.act(0, "close the fixture project", |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until("back at the hub", 20, |w| !studio(w).is_open());
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        // (`volley::run` closes its project at the end; the editor on Volley's own script is the
        // `i3volley` and `i3play` scenarios, which open it themselves)
        volley::run(&mut p, &shots, &tmp);
        i1::run(&mut p, &shots, &tmp);
        i2::play(&mut p, &shots, &tmp);
        p.act(8, "done", |_, _| {});
        return p.0;
    }

    // ---- 3. every Studio page, by the palette ------------------------------------------------
    for (page, title) in [
        (pages::ASSETS, "Assets"),
        (pages::HIERARCHY, "Hierarchy"),
        (pages::BUILD, "Build"),
        (pages::CONSOLE, "Console"),
    ] {
        p.act(2, "away from the page", |w, _| {
            w.write_message(InspectorUiCommand::Show(Panel::Materials));
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.profiler".into(),
            )));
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
                is_on(w, page),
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
        p.until("the page is ready", 60, move |w| page_ready(w, page));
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
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.profiler".into(),
            )));
        });
        p.until("the Materials page", 10, |w| {
            page_ready(w, Panel::Materials)
        });
        p.keys(CS, key, 3);
        p.until("the page is ready", 60, move |w| page_ready(w, page));
        p.act(1, "shortcut check", move |w, r| {
            r.ok(is_on(w, page), format!("{name} opens {}", page.id()));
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

    sh2::idle(&mut p, &shots);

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
            is_on(w, pages::BUILD),
            "starting a build shows the Build panel",
        );
    });
    p.until("the build to finish", 240, |w| {
        !session(w).build_running() && session(w).build_state().finished.is_some()
    });
    p.act(12, "the failure, with its file and line", |w, r| {
        let st = session(w).build_state();
        r.ok(
            st.finished.as_ref().map(|f| f.outcome) == Some(Outcome::Failed),
            "the build of the broken crate failed",
        );
        r.ok(
            st.errors() == 1,
            format!("with one error ({})", st.errors()),
        );
        let place = st
            .diagnostics
            .iter()
            .find(|d| !d.is_summary())
            .and_then(|d| d.primary_span())
            .map(|s| (s.file.clone(), s.line_start));
        r.ok(
            place == Some(("src/main.rs".to_string(), 2)),
            format!("at src/main.rs:2 ({place:?})"),
        );
        let rows = w
            .query::<&Clickable>()
            .iter(w)
            .filter(|c| {
                matches!(
                    &c.command,
                    StudioCommand::BuildOut(crate::build_ui::BuildCmd::Select(_))
                )
            })
            .count();
        r.ok(
            rows == 1,
            format!("the Build page lists it as one block whose link opens src/main.rs ({rows})"),
        );
    });
    p.shot(&shots, "shell_build_failed");
    sh2::failed(&mut p, &shots);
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
    sh2::built(&mut p);
    sh2::play(&mut p, &root);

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
    p.act(
        4,
        "the toolbar's undo label and the project bar's path",
        |w, r| {
            let undo = w
                .query::<&Text>()
                .iter(w)
                .find(|t| t.0.starts_with("Undo:"))
                .map(|t| t.0.clone());
            r.ok(
                undo.as_deref().is_some_and(|t| t.len() > "Undo:".len()),
                format!("the toolbar names the next undo step, not an empty \"Undo:\" ({undo:?})"),
            );
            let root = session(w).root().display().to_string();
            let tip = w
                .query::<&bevy_prism::inspector::widgets::kit::Tooltip>()
                .iter(w)
                .any(|t| t.body.as_deref() == Some(root.as_str()));
            r.ok(
                tip,
                "the top bar's project chip has a tooltip with the whole path",
            );
            let chip = w.query::<&Text>().iter(w).any(|t| t.0 == "demo");
            r.ok(chip, "the project chip shows the folder's name");
        },
    );
    p.shot(&shots, "document_dirty");
    p.keys(&[COMMAND], KeyCode::KeyZ, 2);
    // (the shortcut is read a frame or two later in a long run: wait for the text, then assert)
    p.until("the undo ran", 20, |w| doc_text(w, MAT) == ROCK);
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

    // ---- 9b. the asset browser (S3) -----------------------------------------------------------
    s3(&mut p, &shots, &root);

    // ---- 9c. the scene model (S4) -------------------------------------------------------------
    s4(&mut p, &shots, &root);

    // ---- 9d. the viewport (S5) ----------------------------------------------------------------
    // The stage was framed for a window with only the right zone beside it: S5 runs with the left
    // and bottom docks hidden, the same area it always had.
    p.act(
        3,
        "hide the left and bottom docks for the viewport",
        |w, _| {
            for d in [
                prism_studio_core::dock::Dock::Left,
                prism_studio_core::dock::Dock::Bottom,
            ] {
                w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Toggle(d)));
            }
        },
    );
    viewport::s5(&mut p, &shots, &root);
    p.act(3, "show them again", |w, _| {
        for d in [
            prism_studio_core::dock::Dock::Left,
            prism_studio_core::dock::Dock::Bottom,
        ] {
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Toggle(d)));
        }
    });

    // ---- 9e. Prism's panels hosted as documents (S6) -------------------------------------------
    // From the next one on, each scenario starts from the same project (57d): the one this left.
    hosted::s6(&mut p, &shots, &root);
    snapshot(&mut p, &root);

    // ---- 9f. Instances, variants and Apply to prefab (S8): the Studio 0.2 gate scenario ----------
    fresh(&mut p, &root);
    instances::s8(&mut p, &shots, &root);

    // ---- 9f2. Data assets (S9) ----------------------------------------------------------------
    fresh(&mut p, &root);
    data::s9(&mut p, &shots, &root);

    // ---- 9g. Play and the link (S7) -----------------------------------------------------------
    fresh(&mut p, &root);
    play::s7(&mut p, &shots, &root);

    // ---- 9h. the shell frame (SH1) ------------------------------------------------------------
    fresh(&mut p, &root);
    dock::sh1(&mut p, &shots, &root);
    fresh(&mut p, &root);
    i2::tools(&mut p, &shots, &root);

    // ---- 9i. the stage: viewport toolbar, Game tab (SH3) ---------------------------------------
    fresh(&mut p, &root);
    sh3::run(&mut p);

    // ---- 9j. Details II: Enabled, multi-edit, the component menu (D1) ----------------------------
    fresh(&mut p, &root);
    d1::run(&mut p, &root);
    fresh(&mut p, &root);
    i5::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    i6::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    k1::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    k2::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    k2fix::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    k3::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    k4::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    k5::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    pkgassets::run(&mut p, &shots, &root);
    fresh(&mut p, &root);
    prefabs::run(&mut p, &root);

    // ---- 9k. Hierarchy II and typed drag and drop (H1) -------------------------------------------
    fresh(&mut p, &root);
    h1::run(&mut p, &root);
    fresh(&mut p, &root);
    s11::run(&mut p, &root);
    fresh(&mut p, &root);
    s12::run(&mut p, &root);
    fresh(&mut p, &root);
    i3::run(&mut p, &root);

    // ---- 10. back to the hub -----------------------------------------------------------------
    p.palette("Close project", "studio.close_project", |w, r| {
        r.ok(!studio(w).is_open(), "Close project goes back to the hub");
        r.ok(!w.resource::<InspectorUi>().open, "and closes the shell");
    });

    // ---- 11. Volley as a Studio project: its content, from the hub ------------------------------
    {
        let tmp = root.parent().map(Path::to_path_buf).unwrap_or(root.clone());
        volley::run(&mut p, &shots, &tmp);
        // (`volley::run` closes its project: the editor checks open a copy of Volley each, as their
        // own scenarios do, and leave through the hub, discarding what they typed)
        let to_hub = |p: &mut Prog| {
            p.act(0, "close Volley", |w, _| {
                w.write_message(StudioCommand::CloseProject);
            });
            p.act(2, "discard what is unsaved", |w, _| {
                w.write_message(StudioCommand::Answer(Answer::Discard));
            });
            p.until("back at the hub", 30, |w| !studio(w).is_open());
        };
        i3::open_volley(&mut p, &tmp);
        i4::on_volley(&mut p, &shots);
        to_hub(&mut p);
        i3::open_volley(&mut p, &tmp);
        i3::on_volley(&mut p);
        to_hub(&mut p);
        i3::open_volley(&mut p, &tmp);
        i6::on_volley(&mut p, &shots);
        to_hub(&mut p);
        // ---- 12. The embedded Game view (S13): the built Volley, in the Game tab ---------------
        s13::run(&mut p, &shots, &tmp);
        i1::run(&mut p, &shots, &tmp);
        i2::play(&mut p, &shots, &tmp);
        // ---- 13. The Game tab's preview and the Problems panel (UX1c), each on its own copy ------
        gamepreview::run(&mut p, &shots, &root);
        to_hub(&mut p);
        problems::run(&mut p, &shots, &root);
        to_hub(&mut p);
    }
    p.act(8, "done", |_, _| {});
    p.0
}
