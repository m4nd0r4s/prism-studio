//! S12 (Script integration II) in the scripted check, against a real game thread: a Gobo VM that
//! runs coroutine tasks and serves `gobo-dap` on a real TCP port (`debug::fixture`).
//!
//! A gutter click sets a breakpoint, Attach connects, the breakpoint inside a coroutine stops the
//! game (the Debugger tab shows the stack, the variables, a watch; the REPL evaluates in the
//! frame; the script editor is at the line), step and continue run on; the reload report is in the
//! Debugger; the test runner runs the project's `@test`s and a failure opens its line.

use super::*;
use crate::debug_ui::DebugCmd;
use crate::ui::StudioButton;
use prism_studio_core::debug::{State, fixture};
use prism_studio_core::testrun::Status;
use std::sync::Mutex;

const BRAIN: &str = "assets/scripts/brain.gobo";
const TESTS: &str = "assets/scripts/s12tests.gobo";

const BRAIN_TEXT: &str = "use time::wait\n\ncoro fn brain(n: int) {\n    let a = n + 1\n    wait(1.0)\n    let b = a + 1\n    wait(1.0)\n    let c = b + 1\n}\ncoro fn idle() {\n    wait(100.0)\n}\ncoro fn run() {\n    brain(10)\n}\n";

const TESTS_TEXT: &str = "use editor::@test\n\n@test fn adds() {\n    assert_eq(1 + 1, 2)\n}\n\n@test fn broken() {\n    assert_eq(1 + 1, 3)\n}\n";

static GAME: Mutex<Option<fixture::Game>> = Mutex::new(None);

fn dbg(w: &World) -> &prism_studio_core::debug::Debugger {
    &studio(w).debug.dbg
}

fn send(w: &mut World, c: DebugCmd) {
    w.write_message(StudioCommand::Debug(c));
}

/// Presses the control that sends `want` (a row, a gutter strip, a button).
fn press(w: &mut World, want: &DebugCmd) -> bool {
    let cmd = w
        .query::<&Clickable>()
        .iter(w)
        .map(|c| c.command.clone())
        .find(|c| matches!(c, StudioCommand::Debug(d) if *d == *want));
    match cmd {
        Some(c) => {
            w.write_message(c);
            true
        }
        None => false,
    }
}

fn button(w: &mut World, want: &DebugCmd) -> bool {
    let cmd = w
        .query::<&StudioButton>()
        .iter(w)
        .map(|c| c.0.clone())
        .find(|c| matches!(c, StudioCommand::Debug(d) if *d == *want));
    match cmd {
        Some(c) => {
            w.write_message(c);
            true
        }
        None => false,
    }
}

fn texts(w: &mut World) -> Vec<String> {
    w.query::<&Text>().iter(w).map(|t| t.0.clone()).collect()
}

fn abs_of(w: &World, rel: &str) -> String {
    studio(w).debug_path(rel).unwrap_or_default()
}

pub fn run(p: &mut Prog, root: &Path) {
    let dir = root.to_path_buf();
    p.act(
        2,
        "S12: write the scripts, open the Debugger tab and the script",
        move |w, _| {
            let _ = fs::create_dir_all(dir.join("assets/scripts"));
            let _ = fs::write(dir.join(BRAIN), BRAIN_TEXT);
            let _ = fs::write(dir.join(TESTS), TESTS_TEXT);
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.debugger".into(),
            )));
            w.write_message(StudioCommand::OpenDocument {
                rel: BRAIN.into(),
                line: None,
            });
        },
    );
    p.until("the script editor shows brain.gobo", 30, |w| {
        studio(w).view.mode == crate::model::ViewMode::Script
            && studio(w)
                .session()
                .and_then(|s| s.docs().active().map(str::to_string))
                .as_deref()
                == Some(BRAIN)
            && w.query::<&crate::script_ui::Gutter>()
                .iter(w)
                .any(|g| g.built.0 != u64::MAX && g.rel == BRAIN)
    });
    p.act(
        4,
        "S12: the Debugger tab says it is not attached; a gutter click sets a breakpoint",
        |w, r| {
            r.ok(
                texts(w).iter().any(|t| t.starts_with("Not attached")),
                "the Debugger says it is not attached",
            );
            let abs = abs_of(w, BRAIN);
            // the game: coroutines run and the adapter listens on a real port
            let g = fixture::start(BRAIN_TEXT, &abs, &["run", "idle"], 0.5).expect("fixture game");
            w.resource_mut::<Studio>().debug.addr = g.addr.clone();
            *GAME.lock().unwrap() = Some(g);
            r.ok(
                press(
                    w,
                    &DebugCmd::ToggleBreakpoint {
                        rel: BRAIN.into(),
                        line: 6,
                    },
                ),
                "the gutter has a click target on line 6",
            );
        },
    );
    p.until("the breakpoint is set and drawn", 10, |w| {
        let abs = abs_of(w, BRAIN);
        dbg(w).has_breakpoint(&abs, 6)
            && w.query::<&Clickable>().iter(w).any(|c| {
                matches!(
                    &c.command,
                    StudioCommand::Debug(DebugCmd::ToggleBreakpoint { line: 6, .. })
                )
            })
            && gutter_dots(w) == 1
    });
    p.act(
        4,
        "S12: the breakpoint is listed; attach to the game",
        |w, r| {
            r.ok(gutter_dots(w) == 1, "one red dot in the gutter");
            r.ok(
                texts(w).iter().any(|t| t == "brain.gobo:6"),
                "the Debugger lists brain.gobo:6",
            );
            r.ok(button(w, &DebugCmd::Attach), "Attach is a button");
        },
    );
    p.until(
        "the game stops at the breakpoint inside the coroutine",
        20,
        |w| {
            dbg(w).state == State::Stopped
                && !dbg(w).stack.is_empty()
                && dbg(w).scopes.iter().any(|s| !s.vars.is_empty())
        },
    );
    p.until(
        "the Debugger shows the stop and the script is at the line",
        10,
        |w| {
            studio(w).view.mode == crate::model::ViewMode::Script
                && texts(w)
                    .iter()
                    .any(|t| t.starts_with("Paused at brain.gobo:6"))
                && w.query::<&Clickable>()
                    .iter(w)
                    .any(|c| matches!(&c.command, StudioCommand::Debug(DebugCmd::Frame(0))))
        },
    );
    p.act(
        8,
        "S12: stack, threads, locals and the editor at the stop",
        |w, r| {
            let d = dbg(w);
            let stop = d.stop.clone().unwrap();
            r.ok(
                stop.reason == "breakpoint" && stop.thread > 1,
                format!("a breakpoint in a coroutine task, its own thread ({stop:?})"),
            );
            r.ok(
                d.stack[0].name == "brain"
                    && d.stack[0].line == 6
                    && d.stack.iter().any(|f| f.name == "run"),
                format!("brain at line 6 called by run ({:?})", d.stack),
            );
            r.ok(
                d.threads.len() >= 3,
                format!("a thread per task ({:?})", d.threads),
            );
            let a = d
                .scopes
                .iter()
                .flat_map(|s| &s.vars)
                .find(|v| v.name == "a");
            r.ok(
                a.is_some_and(|v| v.value == "11"),
                format!("local a is 11 ({a:?})"),
            );
            let t = texts(w);
            r.ok(
                t.iter().any(|x| x == "11")
                    && t.iter().any(|x| {
                        x == "LOCALS" || x == "Locals" || x.eq_ignore_ascii_case("locals")
                    }),
                "the Debugger draws the locals",
            );
            r.ok(
                studio(w)
                    .session()
                    .and_then(|s| s.docs().active().map(str::to_string))
                    .as_deref()
                    == Some(BRAIN),
                "the script is the active document",
            );
            let abs = abs_of(w, BRAIN);
            r.ok(
                studio(w).debug.stopped_at() == Some((abs.as_str(), 6)),
                "the editor knows the stopped line",
            );
            let band = w.query::<(&Clickable, &Children)>().iter(w).any(|(c, k)| {
                matches!(
                    &c.command,
                    StudioCommand::Debug(DebugCmd::ToggleBreakpoint { line: 6, .. })
                ) && k.len() == 2
            });
            r.ok(
                band,
                "line 6's gutter has the breakpoint dot and the stopped band",
            );
            r.ok(
                button_enabled(w, &DebugCmd::Continue),
                "Continue is enabled while stopped",
            );
        },
    );
    p.act(
        2,
        "S12: a watch and a REPL line evaluate in the frame",
        |w, _| {
            send(w, DebugCmd::AddWatch("a + 1".into()));
            send(w, DebugCmd::Repl("n * 2".into()));
        },
    );
    p.until("both are answered", 10, |w| {
        let d = dbg(w);
        d.watches.first().is_some_and(|x| x.1 == "12")
            && d.repl
                .first()
                .is_some_and(|l| l.output.as_deref() == Some("20"))
    });
    p.act(
        4,
        "S12: the REPL tab shows the answer; step over",
        |w, r| {
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.repl".into(),
            )));
            r.ok(
                texts(w).iter().any(|t| t == "12"),
                "the Debugger's watch shows 12",
            );
            send(w, DebugCmd::StepOver);
        },
    );
    p.until("the step stops the game again, further down", 10, |w| {
        let d = dbg(w);
        d.state == State::Stopped
            && d.stop.as_ref().is_some_and(|s| s.reason == "step")
            && d.stack.first().is_some_and(|f| f.line > 6)
    });
    p.act(
        4,
        "S12: the REPL tab has the line and its answer; remove the breakpoint and continue",
        |w, r| {
            r.ok(
                texts(w).iter().any(|t| t == "› n * 2") || texts(w).iter().any(|t| t == "20"),
                "the REPL tab shows the typed line and 20",
            );
            let abs = abs_of(w, BRAIN);
            r.ok(
                press(
                    w,
                    &DebugCmd::ToggleBreakpoint {
                        rel: BRAIN.into(),
                        line: 6,
                    },
                ),
                "the gutter click toggles it off",
            );
            let _ = abs;
            send(w, DebugCmd::Continue);
        },
    );
    p.until("the game runs and the breakpoint is gone", 10, |w| {
        let abs = abs_of(w, BRAIN);
        dbg(w).state == State::Running && !dbg(w).has_breakpoint(&abs, 6) && gutter_dots(w) == 0
    });
    p.act(2, "S12: detach", |w, r| {
        send(w, DebugCmd::Detach);
        r.ok(true, "detach sent");
    });
    p.until("detached", 10, |w| dbg(w).state == State::Disconnected);
    p.act(2, "S12: the game is stopped", |_, _| {
        *GAME.lock().unwrap() = None;
    });

    // ---- the reload report ---------------------------------------------------------------------
    p.act(
        4,
        "S12: a reload report is listed with what it changed; a rejection says the old code runs",
        |w, r| {
            use prism_studio_core::reload::parse;
            let ok = parse("reloaded: reloaded · 3 behaviours · 5 instances · 2 systems · 1 fields migrated · 0 defaults · 0 dropped · 2 tasks restarted · 1 aborted · 4.1 ms");
            let bad = parse("reload rejected, the old scripts keep running:\nship.gobo:12:5: unknown name `speeed`");
            let d = &mut w.resource_mut::<Studio>().debug;
            d.note_reload("assets/scripts/ship.gobo", true, ok.as_ref(), Some(394));
            d.note_reload("assets/scripts/ship.gobo", false, bad.as_ref(), None);
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.debugger".into(),
            )));
            r.ok(true, "two reloads noted");
        },
    );
    p.until("the Debugger lists the reloads", 10, |w| {
        let t = texts(w);
        t.iter()
            .any(|x| x.contains("2 tasks restarted") && x.contains("1 fields migrated"))
            && t.iter()
                .any(|x| x.starts_with("kept the old code") && x.contains("speeed"))
    });

    // ---- the body scrolls ------------------------------------------------------------------------
    // 60 breakpoints are more than the panel is tall: the sections below them must stay reachable
    p.act(2, "S12: 60 breakpoints overflow the Debugger", |w, _| {
        for line in 1..=60 {
            send(
                w,
                DebugCmd::ToggleBreakpoint {
                    rel: BRAIN.into(),
                    line,
                },
            );
        }
    });
    p.act(1, "S12: the Debugger tab is shown", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.debugger".into(),
        )));
    });
    p.until("the Debugger body is taller than the panel", 10, |w| {
        dbg_scroll(w).is_some_and(|e| {
            w.get::<bevy::ui::ComputedNode>(e)
                .is_some_and(|n| n.size().y > 30.0 && n.content_size().y > n.size().y + 10.0)
        })
    });
    p.act(
        2,
        "S12: the body is a scroll area; the pointer goes over it",
        |w, r| {
            let e = dbg_scroll(w).expect("the scroll area");
            let n = w.get::<bevy::ui::ComputedNode>(e).unwrap();
            r.ok(
                w.get::<bevy::ui::ScrollPosition>(e).is_some_and(|s| s.y == 0.0)
                    && n.content_size().y > n.size().y,
                format!(
                    "the content ({:.0} px) is taller than the panel ({:.0} px) and starts at the top",
                    n.content_size().y * n.inverse_scale_factor(),
                    n.size().y * n.inverse_scale_factor()
                ),
            );
            let at = super::i3::center_of(w, e).expect("its place");
            super::i3::mouse_to(w, at);
        },
    );
    p.act(3, "S12: the wheel scrolls the body", |w, _| {
        let window = w
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(w)
            .unwrap();
        // winit's stream and Bevy's own message, as the real wheel makes them
        let wheel = bevy::input::mouse::MouseWheel {
            unit: bevy::input::mouse::MouseScrollUnit::Pixel,
            x: 0.0,
            y: -400.0,
            window,
            phase: bevy::input::touch::TouchPhase::Moved,
        };
        w.write_message(bevy::window::WindowEvent::from(wheel));
        w.write_message(wheel);
    });
    p.until("the body scrolled down", 10, |w| {
        dbg_scroll(w)
            .and_then(|e| w.get::<bevy::ui::ScrollPosition>(e))
            .is_some_and(|s| s.y > 0.0)
    });
    p.act(2, "S12: the last section can be reached", |w, r| {
        let e = dbg_scroll(w).expect("the scroll area");
        let y = w.get::<bevy::ui::ScrollPosition>(e).map_or(0.0, |s| s.y);
        r.ok(y > 100.0, format!("the wheel moved the body {y:.0} px"));
        send(w, DebugCmd::ClearBreakpoints);
    });

    // ---- tests ---------------------------------------------------------------------------------
    p.act(2, "S12: run the tests", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
            "studio.tests".into(),
        )));
    });
    p.until("the Tests tab is built", 10, |w| {
        w.query::<&Clickable>().iter(w).any(|_| true)
            && button_exists(w, &DebugCmd::RunTests(String::new()))
    });
    p.act(2, "S12: press Run all", |w, r| {
        r.ok(
            button(w, &DebugCmd::RunTests(String::new())),
            "Run all is a button",
        );
    });
    p.until("the results arrive", 30, |w| {
        let t = &studio(w).debug.tests;
        t.ran && !t.running
    });
    p.act(
        6,
        "S12: one passed, one failed; the failure points at its line; a click opens it",
        |w, r| {
            let t = &studio(w).debug.tests;
            r.ok(
                t.errors.iter().all(|e| e.file.ends_with("ship.gobo")),
                format!(
                    "only the file that names a host type is left out ({:?})",
                    t.errors
                ),
            );
            let (pass, fail) = (t.passed(), t.failed());
            r.ok(
                pass >= 1 && fail == 1,
                format!(
                    "{pass} passed, {fail} failed ({:?})",
                    t.cases
                        .iter()
                        .map(|c| (&c.name, c.status))
                        .collect::<Vec<_>>()
                ),
            );
            let bad = t.cases.iter().find(|c| c.status == Status::Failed).cloned();
            let at = bad.as_ref().and_then(|c| c.at.clone());
            r.ok(
                at.as_ref()
                    .is_some_and(|(f, l, _)| f.ends_with("s12tests.gobo") && *l == 8),
                format!("the failure is at s12tests.gobo:8 ({at:?})"),
            );
            r.ok(
                texts(w)
                    .iter()
                    .any(|x| x.contains("passed") && x.contains("1 failed")),
                "the summary says passed and 1 failed",
            );
            if let Some((f, l, c)) = at {
                let cmd = DebugCmd::OpenAt {
                    abs: f.to_string_lossy().into_owned(),
                    line: l,
                    col: c,
                };
                r.ok(press(w, &cmd), "the failing row is a link to the source");
            }
        },
    );
    p.until("the failing line is open in the script editor", 15, |w| {
        studio(w)
            .session()
            .and_then(|s| s.docs().active().map(str::to_string))
            .as_deref()
            == Some(TESTS)
            && studio(w).view.mode == crate::model::ViewMode::Script
    });
    p.act(2, "S12: rerun the failing test alone", |w, r| {
        let name = studio(w)
            .debug
            .tests
            .cases
            .iter()
            .find(|c| c.status == Status::Failed)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        r.ok(
            button(w, &DebugCmd::RerunTest(name.clone())),
            format!("{name} has a rerun button"),
        );
    });
    p.until("the rerun finishes with one case", 30, |w| {
        let t = &studio(w).debug.tests;
        !t.running && t.cases.len() == 1 && t.cases[0].status == Status::Failed
    });
}

/// The scroll area of the Debugger's body.
fn dbg_scroll(w: &mut World) -> Option<Entity> {
    use crate::debug_ui::DRegion;
    let areas: Vec<Entity> = w
        .query_filtered::<Entity, With<bevy::ui_widgets::ScrollArea>>()
        .iter(w)
        .collect();
    areas.into_iter().find(|&a| {
        let mut at = Some(a);
        while let Some(e) = at {
            if w.get::<DRegion>(e).is_some_and(|r| *r == DRegion::DbgBody) {
                return true;
            }
            at = w.get::<ChildOf>(e).map(|c| c.parent());
        }
        false
    })
}

fn gutter_dots(w: &mut World) -> usize {
    w.query::<(&Clickable, &Children)>()
        .iter(w)
        .filter(|(c, k)| {
            matches!(
                &c.command,
                StudioCommand::Debug(DebugCmd::ToggleBreakpoint { .. })
            ) && !k.is_empty()
        })
        .count()
}

fn button_exists(w: &mut World, want: &DebugCmd) -> bool {
    w.query::<&StudioButton>()
        .iter(w)
        .any(|c| matches!(&c.0, StudioCommand::Debug(d) if *d == *want))
}

fn button_enabled(w: &mut World, want: &DebugCmd) -> bool {
    use bevy::ui::InteractionDisabled;
    w.query::<(&StudioButton, Option<&InteractionDisabled>)>()
        .iter(w)
        .any(|(c, off)| matches!(&c.0, StudioCommand::Debug(d) if *d == *want) && off.is_none())
}
