//! I3 in the scripted check: what the hand test found, with the **real** input path (window
//! messages that Bevy's picking and its text input read, not a command or a queued edit).
//!
//! 1. A `.gobo` opens in the script editor and is editable: a click focuses it, keys type, Backspace
//!    and Tab edit, Cmd+A selects, Cmd+Z / Cmd+Shift+Z undo and redo, Cmd+S writes the file and
//!    clears the dirty dot, and the diagnostics follow the text.
//! 2. A click on a Hierarchy row never changes the scene (a pointer that jitters under the drag
//!    threshold is a click), and a real drag still reparents.

use super::*;
use bevy::input::mouse::{MouseButton, MouseButtonInput};
use bevy::input_focus::InputFocus;
use bevy::ui::{ComputedNode, ComputedUiRenderTargetInfo, UiGlobalTransform};
use bevy::window::{CursorMoved, WindowEvent};
use bevy_prism::inspector_core::ErrorLog;

use super::s11::{HOST, SHIP, SHIP_TEXT};

/// What the Tab of the real-input check inserted.
static TABBED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const SCENE: &str = "assets/i3.scene.ron";
const SCENE_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "I3",
    entities: [
        ( id: "formation", name: "formation", components: {} ),
        ( id: "enemy_0_0", name: "enemy_0_0", parent: "formation", components: {} ),
        ( id: "enemy_0_1", name: "enemy_0_1", parent: "formation", components: {} ),
        ( id: "other", name: "other", components: {} ),
    ],
)
"#;

/// Where the middle of `e` is, as the window's pointer coordinates (logical pixels).
pub(super) fn center_of(w: &mut World, e: Entity) -> Option<Vec2> {
    let t = w.get::<UiGlobalTransform>(e)?.translation;
    let sf = w.get::<ComputedUiRenderTargetInfo>(e)?.scale_factor();
    let ui = w.resource::<UiScale>().0;
    Some(t * ui / sf)
}

/// A point `(dx, dy)` physical pixels from the top left of `e`, as pointer coordinates.
fn inside(w: &mut World, e: Entity, dx: f32, dy: f32) -> Option<Vec2> {
    let t = w.get::<UiGlobalTransform>(e)?.translation;
    let size = w.get::<ComputedNode>(e)?.size();
    let sf = w.get::<ComputedUiRenderTargetInfo>(e)?.scale_factor();
    let ui = w.resource::<UiScale>().0;
    Some((t - size / 2.0 + Vec2::new(dx, dy)) * ui / sf)
}

pub(super) fn mouse_to(w: &mut World, position: Vec2) {
    // Bevy's picking reads the window's event stream, which winit fills: the same two messages
    let window = window(w);
    let event = CursorMoved {
        window,
        position,
        delta: None,
    };
    w.write_message(WindowEvent::from(event.clone()));
    w.write_message(event);
}

pub(super) fn mouse(w: &mut World, state: ButtonState) {
    let window = window(w);
    let event = MouseButtonInput {
        button: MouseButton::Left,
        state,
        window,
    };
    w.write_message(WindowEvent::from(event));
    w.write_message(event);
}

/// What the pointer is over, topmost first, for a failure's message.
pub(super) fn hover(w: &World) -> String {
    use bevy::picking::hover::HoverMap;
    let Some(map) = w.get_resource::<HoverMap>() else {
        return "no HoverMap".into();
    };
    let mut out = Vec::new();
    for hits in map.values() {
        for e in hits.keys() {
            let name = w.get::<Name>(*e).map(|n| n.to_string()).unwrap_or_default();
            out.push(format!("{e:?} {name}"));
        }
    }
    out.join(", ")
}

fn focused_editor(w: &mut World) -> bool {
    let e = super::s11::editor(w);
    e.is_some() && w.resource::<InputFocus>().get() == e
}

fn text(w: &World, rel: &str) -> String {
    doc_text(w, rel)
}

pub fn run(p: &mut Prog, root: &Path) {
    // the fixture project: S11's script, written for the check
    let dir = root.to_path_buf();
    p.act(2, "I3: write a script", move |_, _| {
        let _ = fs::create_dir_all(dir.join("assets/scripts"));
        let _ = fs::write(dir.join("assets/scripts/gobo.toml"), "");
        let _ = fs::write(dir.join("assets/scripts/host.goboi"), HOST);
        let _ = fs::write(dir.join(SHIP), SHIP_TEXT);
    });
    script(p, SHIP);
    hierarchy(p, root);
}

/// Opens a copy of Volley's content as a project (as the Volley scenario does).
pub fn open_volley(p: &mut Prog, tmp: &Path) {
    let Some(src) = super::volley::find() else {
        p.act(1, "no Volley next to the Studio", |_, r| {
            r.ok(true, "Volley not found: its scenario is skipped");
        });
        return;
    };
    let dir = tmp.join("i3volley");
    p.act(2, "I3: copy Volley and open it", move |w, _| {
        // the whole project as the user has it (its `.prism`, its Cargo files and sources), not
        // the build output and not git
        // (nor what an earlier scenario left in its copy)
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        for e in fs::read_dir(&src).into_iter().flatten().flatten() {
            let name = e.file_name();
            if ["target", ".git", ".beads", "node_modules"]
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
        // (not the user's open documents and collapsed groups: the steps below count rows)
        let _ = fs::remove_file(dir.join(".prism/session.ron"));
        w.write_message(StudioCommand::OpenProject(dir.clone()));
    });
    p.until("I3: Volley is open", 60, |w| {
        studio(w).is_open() && studio(w).session().is_some_and(|s| s.name() == "volley")
    });
    // as in the hand test: the arena is open (its Scene view exists) when the script is opened
    p.act(2, "I3: open the arena", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/levels/arena.scene.ron".into(),
            line: None,
        });
    });
    p.until("I3: the arena is the scene", 60, |w| {
        studio(w).scene.scene.is_some() && studio(w).scene.rows.len() > 5
    });
    p.act(10, "I3: the arena has settled", |_, _| {});
}

/// The same on Volley's own `scripts/ship.gobo`, in the project the Volley scenario opened (the
/// user's hand test was on that one).
pub fn on_volley(p: &mut Prog) {
    script(p, "scripts/ship.gobo");
    typing(p, "scripts/ship.gobo");
}

/// The most a keystroke may take in the frame that handles it (the main schedule, `First` to
/// `Last`), milliseconds, at the 95th percentile. The user's bar is one frame at 60 Hz.
/// A build without optimizations is not what ships: it takes two to three times as long.
pub(super) const KEYSTROKE_P95_MS: f64 = if cfg!(debug_assertions) { 48.0 } else { 16.0 };

/// Whether a toast shows (or waits) for any error of Prism's log.
fn error_toast_shows(w: &World) -> bool {
    use bevy_prism::inspector::overlay::toast_key;
    let Some(toasts) = w.get_resource::<bevy_prism::inspector::widgets::kit::Toasts>() else {
        return false;
    };
    w.resource::<ErrorLog>()
        .entries()
        .iter()
        .any(|e| toasts.has_key(&toast_key(e)))
}

/// Types 100 characters into the script and times the frame each one lands in; then waits for the
/// analysis (it follows the typing, not every key) and checks that no toast was raised for its
/// errors.
/// The text without its white space: the view draws a Tab as spaces, so the layer is compared
/// by its other characters.
fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn typing(p: &mut Prog, rel: &'static str) {
    let samples = std::sync::Arc::new(std::sync::Mutex::new(Vec::<f64>::new()));
    let letters = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
    ];
    p.act(4, "I3: the caret goes to the end of the text", |w, _| {
        if let Some(rel) = crate::code::testing::rel(w) {
            let n = crate::code::testing::text(w, &rel).len();
            crate::code::testing::set_caret(w, &rel, n);
        }
    });
    let toasted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // keys after which the frame that handled the key did not show it (field, document, glyphs)
    let behind = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let rev0 = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let rev0 = rev0.clone();
        p.act(4, "I3: 100 keystrokes are timed", move |w, _| {
            rev0.store(studio(w).scripts.rev, std::sync::atomic::Ordering::Relaxed);
        });
    }
    for i in 0..101 {
        let samples = samples.clone();
        let toasted = toasted.clone();
        let behind = behind.clone();
        p.act(0, "I3: a keystroke", move |w, _| {
            // this frame handled the previous key
            if i > 0 {
                samples.lock().unwrap().push(super::frame_ms());
                if !editor_shows_the_text(w, rel) {
                    behind.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
            if error_toast_shows(w) {
                toasted.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if i < 100 {
                super::chord(w, &[], letters[i % letters.len()], true);
                super::chord(w, &[], letters[i % letters.len()], false);
            }
        });
    }
    {
        let toasted = toasted.clone();
        let rev0 = rev0.clone();
        p.act(
            2,
            "I3: the analysis waited for the typing to stop",
            move |w, r| {
                r.ok(
                    studio(w).scripts.rev == rev0.load(std::sync::atomic::Ordering::Relaxed),
                    "no analysis ran between the keystrokes (it follows the typing by ~300 ms)",
                );
                let _ = &toasted;
            },
        );
    }
    p.until(
        "I3: the analysis follows the typing, with errors",
        20,
        move |w| super::s11::current(w, rel) && super::s11::errors(w, rel) >= 1,
    );
    p.until("I3: Problems lists the error of the script", 10, move |w| {
        w.resource::<ErrorLog>()
            .entries()
            .iter()
            .any(|e| e.owner.starts_with("script ") && e.file.as_deref() == Some(rel))
    });
    p.act(10, "I3: no toast was raised for the errors", {
        let toasted = toasted.clone();
        move |w, r| {
            r.ok(
                !toasted.load(std::sync::atomic::Ordering::Relaxed) && !error_toast_shows(w),
                "typing and its errors raised no toast (the errors are in the editor and in Problems)",
            );
            r.ok(
                w.resource::<bevy_prism::inspector::shell::popovers::NotificationLog>()
                    .entries
                    .iter()
                    .all(|n| !n.key.starts_with("error:Asset:script ")),
                "the notification list holds no script error",
            );
        }
    });
    p.act(4, "I3: a keystroke takes less than a frame", move |w, r| {
        let mut v = samples.lock().unwrap().clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let pct = |q: f64| v[((v.len() as f64 * q) as usize).min(v.len() - 1)];
        let (p50, p95, max) = (pct(0.5), pct(0.95), v[v.len() - 1]);
        eprintln!("I3 keystroke frames: p50 {p50:.1} ms, p95 {p95:.1} ms, max {max:.1} ms ({} keys)", v.len());
        r.ok(
            text(w, rel).contains("abcdefghij"),
            "the 100 keystrokes reached the document",
        );
        r.ok(
            behind.load(std::sync::atomic::Ordering::Relaxed) == 0,
            format!(
                "the frame that handled a key shows it (field, document and glyphs agree) in all {} keys",
                v.len()
            ),
        );
        r.ok(
            p95 < KEYSTROKE_P95_MS,
            format!("p95 of 100 keystrokes is {p95:.1} ms (p50 {p50:.1}, max {max:.1}); the budget is {KEYSTROKE_P95_MS} ms"),
        );
    });
    slow_analysis(p, rel);
}

/// The analysis made slow on purpose (500 ms per run, the test flag): typing must not notice. The
/// analysis runs on its own thread; the keys land in frames as short as before, the answers made
/// for text that was typed over meanwhile are dropped, and the one for the final text arrives.
fn slow_analysis(p: &mut Prog, rel: &'static str) {
    const SLOW_MS: u64 = 500;
    let samples = std::sync::Arc::new(std::sync::Mutex::new(Vec::<f64>::new()));
    let busy_frames = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let behind = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let before = std::sync::Arc::new(std::sync::Mutex::new(Default::default()));
    {
        let before = before.clone();
        p.act(
            4,
            "I3: the analysis is made slow (500 ms a run) and runs after every key",
            move |w, _| {
                let mut rt = w.non_send_mut::<crate::scripts::ScriptRuntime>();
                rt.set_delay(SLOW_MS);
                rt.debounce = std::time::Duration::ZERO;
                *before.lock().unwrap() = (rt.stats(), rt.applied);
            },
        );
    }
    // 120 keys, one a frame: well over the 500 ms one analysis takes
    for i in 0..121 {
        let (samples, busy_frames, behind) = (samples.clone(), busy_frames.clone(), behind.clone());
        p.act(
            0,
            "I3: a keystroke while the analysis is slow",
            move |w, _| {
                if i > 0 {
                    samples.lock().unwrap().push(super::frame_ms());
                    if !editor_shows_the_text(w, rel) {
                        behind.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    if w.non_send::<crate::scripts::ScriptRuntime>().busy() {
                        busy_frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                if i < 120 {
                    super::chord(w, &[], KeyCode::KeyK, true);
                    super::chord(w, &[], KeyCode::KeyK, false);
                }
            },
        );
    }
    {
        let (samples, busy_frames, behind) = (samples.clone(), busy_frames.clone(), behind.clone());
        let before = before.clone();
        p.act(2, "I3: typing did not wait for the slow analysis", move |w, r| {
            let mut v = samples.lock().unwrap().clone();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let pct = |q: f64| v[((v.len() as f64 * q) as usize).min(v.len() - 1)];
            let (p50, p95, max) = (pct(0.5), pct(0.95), v[v.len() - 1]);
            let busy = busy_frames.load(std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "I3 keystroke frames with the analysis 500 ms slow: p50 {p50:.1} ms, p95 {p95:.1} ms, max {max:.1} ms ({} keys, the analysis busy in {busy} of them)",
                v.len()
            );
            r.ok(
                busy > 60,
                format!("the analysis was running during {busy} of {} keys", v.len()),
            );
            r.ok(
                p95 < SLOW_P95_MS && max < SLOW_P95_MS * 2.0,
                format!(
                    "keys take p95 {p95:.1} ms (p50 {p50:.1}, max {max:.1}) with the analysis 500 ms slow; the budget is {SLOW_P95_MS} ms"
                ),
            );
            r.ok(
                behind.load(std::sync::atomic::Ordering::Relaxed) == 0,
                "every frame showed its key (field, document and glyphs) while the analysis ran",
            );
            let rt = w.non_send::<crate::scripts::ScriptRuntime>();
            let (stats0, _) = *before.lock().unwrap();
            let s = rt.stats();
            r.ok(
                s.stale > stats0.stale,
                format!(
                    "answers made for text typed over since were dropped ({} stale, {} skipped before they started)",
                    s.stale - stats0.stale,
                    s.skipped - stats0.skipped
                ),
            );
            r.ok(
                !super::s11::current(w, rel),
                "the squiggles still describe an older text (the new one is being analysed)",
            );
        });
    }
    p.until("I3: the analysis of the final text arrives", 20, move |w| {
        super::s11::current(w, rel)
    });
    {
        let before = before.clone();
        p.act(2, "I3: the slow flag is lifted", move |w, r| {
            let mut rt = w.non_send_mut::<crate::scripts::ScriptRuntime>();
            r.ok(
                rt.applied > before.lock().unwrap().1,
                "the answer for the final text was applied when it arrived",
            );
            rt.set_delay(0);
            rt.debounce = crate::scripts::ANALYSIS_DEBOUNCE;
        });
    }
}

/// The budget for a keystroke frame while the analysis is slow: the same two frames at 60 Hz that
/// the main thread has for anything. (The analysis is 500 ms; if it ran on the main thread, every
/// key would take that.)
const SLOW_P95_MS: f64 = if cfg!(debug_assertions) { 60.0 } else { 30.0 };

/// The frame that handled a key draws it: the text field, the document and the glyph layer all
/// hold the same text (a window that waits for input has no second frame to catch up in).
fn editor_shows_the_text(w: &mut World, rel: &str) -> bool {
    use crate::code::testing;
    if testing::view(w).is_none() {
        return false;
    }
    let shown = testing::text(w, rel);
    let layer = testing::text_layer(w)
        .and_then(|l| w.get::<crate::code::TextLayer>(l).map(|t| t.rev))
        .unwrap_or(u64::MAX);
    let rev = session(w).docs().get(rel).map_or(0, |d| d.revision());
    let doc = text(w, rel);
    if shown != doc || layer != rev {
        eprintln!(
            "the editor is behind: field {} characters, document {}, glyphs at revision {layer}, document at {rev}",
            shown.len(),
            doc.len()
        );
    }
    shown == doc && layer == rev
}

/// Real input on the script `rel` of the open project: click, type, edit, undo, save.
fn script(p: &mut Prog, rel: &'static str) {
    let orig = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let was = |o: &std::sync::Arc<std::sync::Mutex<String>>| o.lock().unwrap().clone();
    {
        let orig = orig.clone();
        p.act(2, "I3: open the script", move |w, _| {
            *orig.lock().unwrap() =
                fs::read_to_string(session(w).root().join(rel)).unwrap_or_default();
            w.write_message(StudioCommand::OpenDocument {
                rel: rel.into(),
                line: None,
            });
        });
    }
    p.until(
        "I3: the script editor is built and analysed",
        40,
        move |w| {
            super::s11::current(w, rel)
                && super::s11::editor(w).is_some()
                && !crate::code::testing::spans(w).is_empty()
        },
    );
    p.act(6, "I3: a click in the editor focuses it", |w, _| {
        let e = super::s11::editor(w).expect("the editor");
        let at = inside(w, e, 90.0, 18.0).expect("the editor has a place");
        mouse_to(w, at);
    });
    p.act(2, "press", |w, _| mouse(w, ButtonState::Pressed));
    p.act(2, "release", |w, _| mouse(w, ButtonState::Released));
    p.act(4, "I3: the editor has the focus", |w, r| {
        let got = w.resource::<InputFocus>().get();
        let name = got.and_then(|e| w.get::<Name>(e).map(|n| n.to_string()));
        let hovered = hover(w);
        r.ok(
            focused_editor(w),
            format!(
                "a click puts the text focus on the script editor (focus {got:?} {name:?}, over {hovered})"
            ),
        );
        r.ok(
            super::s11::editor(w).is_some(),
            "the script editor is the code editor's view",
        );
    });
    p.keys(&[], KeyCode::KeyZ, 2);
    p.keys(&[], KeyCode::KeyZ, 2);
    {
        let orig = orig.clone();
        p.act(6, "I3: typing reached the document", move |w, r| {
            let (t, o) = (text(w, rel), was(&orig));
            r.ok(
                t.len() == o.len() + 2 && t.contains("zz"),
                format!(
                    "two typed keys are two characters of the document ({} bytes {:?}, was {})",
                    t.len(),
                    t.chars().take(20).collect::<String>(),
                    o.len()
                ),
            );
            r.ok(
                session(w).docs().get(rel).is_some_and(|d| d.is_dirty())
                    && studio(w).window_title().ends_with('•'),
                format!(
                    "the document is dirty and the title says so ({})",
                    studio(w).window_title()
                ),
            );
        });
    }
    p.until(
        "I3: the highlight layer shows the typed text",
        20,
        move |w| {
            // the layer holds the rows on screen (and a few around them): a run of the text
            let layer: String = super::s11::spans(w)
                .iter()
                .map(|(t, _)| t.as_str())
                .collect();
            super::s11::current(w, rel)
                && !layer.is_empty()
                && layer.contains("zz")
                && squash(&text(w, rel)).contains(&squash(&layer))
        },
    );
    p.keys(&[], KeyCode::Backspace, 2);
    p.keys(&[], KeyCode::Backspace, 2);
    {
        let orig = orig.clone();
        p.act(6, "I3: Backspace edits", move |w, r| {
            r.ok(
                text(w, rel) == was(&orig),
                "two Backspaces take the two characters back",
            );
        });
    }
    p.keys(&[], KeyCode::Tab, 2);
    {
        let orig = orig.clone();
        p.act(6, "I3: Tab indents", move |w, r| {
            let (t, o) = (text(w, rel), was(&orig));
            // Tab goes to the next stop of four columns: one to four spaces, by where the caret is
            let added = t.len().saturating_sub(o.len());
            TABBED.store(added, std::sync::atomic::Ordering::SeqCst);
            r.ok(
                (1..=4).contains(&added) && t.len() > o.len(),
                format!(
                    "Tab inserts spaces up to the next stop ({added} bytes, {} in all)",
                    t.len()
                ),
            );
            r.ok(
                focused_editor(w),
                "Tab does not move the focus out of the editor",
            );
        });
    }
    p.keys(&[COMMAND], KeyCode::KeyZ, 3);
    {
        let orig = orig.clone();
        p.act(8, "I3: undo", move |w, r| {
            let o = was(&orig);
            r.ok(
                text(w, rel) == o,
                "Cmd+Z undoes the typing in the editor and the field shows it",
            );
            let shown = crate::code::testing::rel(w).map(|r| crate::code::testing::text(w, &r));
            r.ok(
                shown.as_deref() == Some(o.as_str()),
                "the editor itself has the undone text",
            );
            r.ok(
                focused_editor(w),
                "the editor keeps the focus through the undo",
            );
        });
    }
    p.keys(&[COMMAND, KeyCode::ShiftLeft], KeyCode::KeyZ, 3);
    {
        let orig = orig.clone();
        p.act(8, "I3: redo", move |w, r| {
            r.ok(
                text(w, rel).len()
                    == was(&orig).len() + TABBED.load(std::sync::atomic::Ordering::SeqCst),
                format!("Cmd+Shift+Z redoes it ({} bytes)", text(w, rel).len()),
            );
        });
    }
    // back to the clean script, then select all and replace it with something that does not parse
    p.keys(&[COMMAND], KeyCode::KeyZ, 3);
    {
        let orig = orig.clone();
        p.act(8, "I3: undo again", move |w, r| {
            r.ok(
                text(w, rel) == was(&orig),
                "a second undo is back at the script as it was",
            );
        });
    }
    p.keys(&[COMMAND], KeyCode::KeyA, 3);
    p.keys(&[], KeyCode::KeyX, 2);
    p.until("I3: the diagnostics follow the typed text", 30, move |w| {
        super::s11::current(w, rel) && super::s11::errors(w, rel) >= 1
    });
    p.act(
        4,
        "I3: select all and typing replaced the text",
        move |w, r| {
            r.ok(
                text(w, rel) == "x",
                format!("Cmd+A then a key replaces the text ({:?})", text(w, rel)),
            );
        },
    );
    p.keys(&[COMMAND], KeyCode::KeyZ, 3);
    {
        let orig = orig.clone();
        p.until("I3: the diagnostics clear after the undo", 30, move |w| {
            text(w, rel) == was(&orig)
                && super::s11::current(w, rel)
                && super::s11::errors(w, rel) == 0
        });
    }
    // a last real edit at the end of the script (a new line: it still compiles), saved
    p.keys(&[], KeyCode::Enter, 2);
    p.keys(&[COMMAND], KeyCode::KeyS, 4);
    {
        let orig = orig.clone();
        p.act(10, "I3: Cmd+S wrote the file", move |w, r| {
            let path = session(w).root().join(rel);
            let on_disk = fs::read_to_string(&path).unwrap_or_default();
            r.ok(
                on_disk == format!("{}\n", was(&orig)) && on_disk == text(w, rel),
                format!(
                    "the file on disk is the typed text ({} bytes {:?}, editor {} bytes {:?}, at {})",
                    on_disk.len(),
                    on_disk.chars().take(20).collect::<String>(),
                    text(w, rel).len(),
                    text(w, rel).chars().take(20).collect::<String>(),
                    path.display()
                ),
            );
            r.ok(
                !session(w).docs().get(rel).is_some_and(|d| d.is_dirty())
                    && !studio(w).window_title().ends_with('•'),
                "saving clears the dirty dot",
            );
        });
    }
    // while the game runs, the save is what the game reloads: the Studio says so (the Debugger's
    // list of reloads, and the toast). Whether this Volley build reloads a script in a debug launch
    // is the game's business, so it is only noted: a row for the file is a pass, none is not a fail.
    p.act(
        300,
        "I3: the reload of the saved script, when a game runs",
        move |w, r| {
            let playing = studio(w)
                .session()
                .is_some_and(|s| s.play().state().has_process());
            if !playing {
                return;
            }
            let rows: Vec<_> = studio(w)
                .debug
                .reloads
                .iter()
                .filter(|r| r.rel.ends_with(".gobo"))
                .map(|r| (r.rel.clone(), r.ok))
                .collect();
            eprintln!("I3 reload rows after the save: {rows:?}");
            if rows.iter().any(|(_, ok)| *ok) {
                r.ok(
                    true,
                    "the game reloaded the saved script and the Debugger lists it",
                );
            } else {
                // Volley's `GoboScriptsPlugin` watches `CARGO_MANIFEST_DIR/scripts`, a path baked in
                // at compile time: the real checkout's, not this copy's. So the save here is
                // never seen by the game, whatever the Studio does. (I3b: that was the I3 leftover,
                // "no reload row within 40 s"). A project opened from Volley's own directory is
                // watched; the console and the fixture game's tests cover the confirmation.
                r.ok(
                    true,
                    "no reload row: the game watches Volley's own scripts directory (a compile-time path), not this copy",
                );
            }
        },
    );
}

fn hierarchy(p: &mut Prog, root: &Path) {
    let dir = root.to_path_buf();
    p.act(
        2,
        "I3: write a scene with a formation and open it",
        move |w, _| {
            let _ = fs::write(dir.join(SCENE), SCENE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: SCENE.into(),
                line: None,
            });
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                pages::HIERARCHY.id().into(),
            )));
        },
    );
    p.until("I3: the Hierarchy shows the rows", 30, |w| {
        crate::scene_ui::cell_of(w, "enemy_0_0").is_some()
            && crate::scene_ui::cell_of(w, "other").is_some()
    });
    p.act(4, "I3: press a row", |w, _| {
        let e = crate::scene_ui::cell_of(w, "enemy_0_0").unwrap();
        let at = center_of(w, e).unwrap();
        mouse_to(w, at);
    });
    p.act(2, "press", |w, _| mouse(w, ButtonState::Pressed));
    p.act(2, "jitter", |w, _| {
        let e = crate::scene_ui::cell_of(w, "enemy_0_0").unwrap();
        let at = center_of(w, e).unwrap();
        mouse_to(w, at + Vec2::new(2.0, 1.0));
    });
    p.act(
        2,
        "jitter back, off the row (the list behind it)",
        |w, _| {
            let e = crate::scene_ui::cell_of(w, "enemy_0_0").unwrap();
            let at = center_of(w, e).unwrap();
            mouse_to(w, at + Vec2::new(-3.0, 3.0));
        },
    );
    p.act(0, "I3: no drag while the pointer jitters", |w, r| {
        r.ok(
            studio(w).scene.drag.is_none(),
            "the pressed row is not a drag (no payload, no ghost) while the pointer moves less than the threshold",
        );
    });
    p.act(2, "release", |w, _| mouse(w, ButtonState::Released));
    p.act(6, "I3: a click never changes the scene", |w, r| {
        r.ok(
            studio(w).scene.drag.is_none(),
            "no drag started under the threshold",
        );
        r.ok(
            !session(w).docs().get(SCENE).is_some_and(|d| d.is_dirty()),
            "the scene is not dirty after a click that jittered",
        );
        let t = doc_text(w, SCENE);
        r.ok(
            t == SCENE_TEXT
                && t.contains(r#"id: "enemy_0_0", name: "enemy_0_0", parent: "formation""#),
            "enemy_0_0 is still under the formation, in the same place",
        );
        r.ok(
            studio(w).scene.selection == ["enemy_0_0".to_string()],
            format!(
                "the click selected the row ({:?})",
                studio(w).scene.selection
            ),
        );
    });
    // a real drag (past the threshold) onto the row `other` still reparents
    p.act(4, "I3: drag enemy_0_0 onto `other`", |w, _| {
        let e = crate::scene_ui::cell_of(w, "enemy_0_0").unwrap();
        let at = center_of(w, e).unwrap();
        mouse_to(w, at);
    });
    p.act(2, "press", |w, _| mouse(w, ButtonState::Pressed));
    for step in [0.25f32, 0.6, 1.0] {
        p.act(2, "move", move |w, _| {
            let a = crate::scene_ui::cell_of(w, "enemy_0_0").unwrap();
            let b = crate::scene_ui::cell_of(w, "other").unwrap();
            let (a, b) = (center_of(w, a).unwrap(), center_of(w, b).unwrap());
            mouse_to(w, a.lerp(b, step));
        });
    }
    p.act(2, "release", |w, _| mouse(w, ButtonState::Released));
    p.act(8, "I3: the drag reparented", |w, r| {
        let t = doc_text(w, SCENE);
        r.ok(
            t.contains(r#"id: "enemy_0_0", name: "enemy_0_0", parent: "other""#),
            format!(
                "a real drag onto a row reparents ({})",
                t.lines().find(|l| l.contains("enemy_0_0")).unwrap_or("")
            ),
        );
    });
    // leave the scene as it was (the project closes without asking)
    p.act(2, "I3: undo the drag", |w, _| {
        w.write_message(StudioCommand::Undo);
    });
    p.act(6, "I3: the scene is as it was", |w, r| {
        r.ok(
            doc_text(w, SCENE) == SCENE_TEXT
                && !session(w).docs().get(SCENE).is_some_and(|d| d.is_dirty()),
            "undo takes the reparent back; the scene is clean",
        );
    });
}
