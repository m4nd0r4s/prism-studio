//! The scripted check of Play and the link (session S7): the real Studio window plays a small
//! game, a real process built by a real `cargo build`, and talks to it over the real link.
//!
//! What it does: writes the fixture game into the demo project (a crate that needs nothing but
//! `prism_slp`, with a `studio` feature); presses **Cmd+R** (Play builds, launches, and the game
//! answers `prism.hello`); looks at the Console (the game's stdout and stderr, its structured
//! log events with a place that is a click to the source, filters by level and by search text);
//! the profiler strip; the Live page (the entities, the selection's values, folding); the status
//! item; saves an asset and sees the game's **hot-reload confirmation**; changes Rust source (the
//! note says to restart); **Restart**; **Stop** by the palette (the process is gone); a **crash**
//! (exit code, the panic and where it was, shown as a crash, with the Play button back); and a
//! **build that fails** (nothing starts).

use bevy_prism::inspector::shell::HostStatus;
use prism_slp::Level;
use prism_studio_core::play::PlayState;

use super::*;
use crate::play_ui::{ConsoleCmd, LiveCmd, support};

/// The fixture game: the same program the core's tests launch.
const GAME: &str = include_str!("../../../prism_studio_core/tests/support/fixture_game.rs");
const BROKEN_GAME: &str = "fn main() {\n    let x: i32 = \"not a number\";\n}\n";

fn cargo_toml() -> String {
    format!(
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[features]\nstudio = []\n\n[dependencies]\nprism_slp = {{ path = \"{}/../prism_slp\" }}\nserde_json = \"1\"\n\n[workspace]\n",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn play_state(w: &World) -> PlayState {
    session(w).play().state().clone()
}

fn running(w: &World) -> bool {
    matches!(play_state(w), PlayState::Running { linked: true })
}

/// Whether a process exists (`kill -0`).
fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn console_has(w: &World, f: impl Fn(&prism_studio_core::console::Entry) -> bool) -> bool {
    session(w).play().console().iter().any(f)
}

pub(super) fn studio_note(w: &World, starts: &str) -> bool {
    console_has(w, |e| {
        e.source == prism_studio_core::console::Source::Studio && e.message.starts_with(starts)
    })
}

pub fn s7(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    // ---- the game ----------------------------------------------------------------------------
    {
        let root = root.to_path_buf();
        p.act(2, "write the fixture game", move |_, _| {
            fs::write(root.join("Cargo.toml"), cargo_toml()).expect("Cargo.toml");
            fs::write(root.join("src/main.rs"), GAME).expect("main.rs");
            fs::write(root.join("assets/hot.txt"), "one").expect("hot.txt");
            let _ = fs::remove_file(root.join("crash.flag"));
        });
    }
    // the document of main.rs (open since the build steps) follows the disk
    p.until("src/main.rs follows the disk", 30, |w| {
        doc_text(w, "src/main.rs").contains("hello from stdout")
            || session(w).docs().get("src/main.rs").is_none()
    });

    // ---- Play, by its key --------------------------------------------------------------------
    p.act(4, "Cmd+R", |w, r| {
        r.ok(matches!(play_state(w), PlayState::Idle), "Play starts idle");
        chord(w, &[COMMAND], KeyCode::KeyR, true);
    });
    p.act(1, "release", |w, _| {
        chord(w, &[COMMAND], KeyCode::KeyR, false)
    });
    p.act(3, "Play is building", |w, r| {
        let s = play_state(w);
        r.ok(
            matches!(
                s,
                PlayState::Building | PlayState::Starting | PlayState::Running { .. }
            ),
            format!("Cmd+R starts Play ({s:?})"),
        );
        r.ok(
            w.resource::<InspectorUi>().panel == pages::CONSOLE,
            "and shows the Console page",
        );
    });
    p.until("the game answers prism.hello", 400, |w| running(w));
    {
        p.act(2, "what Play measured", |w, r| {
            let play = session(w).play();
            let t = play.timings();
            let h = play.hello().expect("a hello");
            r.ok(
                h.game == "fixture" && h.slp == 1 && Some(h.pid) == play.pid(),
                format!("prism.hello: game {}, slp/{}, pid {}", h.game, h.slp, h.pid),
            );
            r.ok(alive(h.pid), "the game is its own process, and it is alive");
            r.ok(
                h.pid != std::process::id() && play.port() != 0,
                "not the Studio's pid; a port was picked",
            );
            r.ok(
                session(w)
                    .build_state()
                    .command_line
                    .join(" ")
                    .contains("--features studio"),
                "the build carried the project's `studio` feature",
            );
            let ms = |d: Option<std::time::Duration>| d.map_or(-1.0, |d| d.as_secs_f64() * 1000.0);
            r.ok(
                t.total.is_some() && t.spawn_to_hello.is_some(),
                format!(
                    "time to Play: build {:.0} ms, spawn to hello {:.0} ms, press to hello {:.0} ms",
                    ms(t.build),
                    ms(t.spawn_to_hello),
                    ms(t.total)
                ),
            );
        });
    }

    // ---- the Console -------------------------------------------------------------------------
    p.until("the game's lines and events", 60, |w| {
        let play = session(w).play();
        play.profile().is_some()
            && play.timings().log_latency_count > 0
            && console_has(w, |e| e.message == "fixture started")
            && console_has(w, |e| e.message.contains("low fuel"))
            && console_has(w, |e| e.message.contains("hello from stdout"))
    });
    p.until("the rows are on screen", 30, |w| {
        support::text_on_screen(w, "low fuel") && support::console_rows(w) >= 3
    });
    p.act(10, "the Console's content", |w, r| {
        use prism_studio_core::console::Source;
        let play = session(w).play();
        let c = play.console();
        r.ok(
            c.iter()
                .any(|e| e.source == Source::Stdout && e.message.contains("hello from stdout")),
            "the game's stdout is in the console",
        );
        r.ok(
            c.iter().any(|e| {
                e.source == Source::Stderr
                    && e.level == Level::Warn
                    && e.message.contains("warning on stderr")
            }),
            "and its stderr, as a warning",
        );
        let started = c.iter().find(|e| e.message == "fixture started");
        r.ok(
            started.is_some_and(|e| {
                e.source == Source::Game && e.level == Level::Info && e.target == "fixture"
            }),
            "a structured event keeps its level and target",
        );
        r.ok(
            started
                .and_then(|e| e.at.clone())
                .is_some_and(|a| a.rel == "src/main.rs" && a.line == 1),
            "and the place it names, in a project file (a click opens it)",
        );
        r.ok(
            c.iter()
                .any(|e| e.source == Source::Studio && e.message.starts_with("Linked: fixture")),
            "the Studio notes that the link is up",
        );
        let latency = play.timings().log_latency_mean_ms;
        r.ok(
            latency.is_some_and(|l| l < 1000.0),
            format!(
                "log events reach the console in {:.1} ms on average (max {:.1} ms, {} measured)",
                latency.unwrap_or(-1.0),
                play.timings().log_latency_max_ms.unwrap_or(-1.0),
                play.timings().log_latency_count
            ),
        );
        r.ok(
            support::profiler_bars(w) > 0,
            "the profiler strip draws its bars",
        );
        let hs = w.resource::<HostStatus>();
        r.ok(
            hs.get("studio.play")
                .is_some_and(|i| i.text().starts_with("playing")),
            format!(
                "the status bar shows the play state ({:?})",
                hs.get("studio.play").map(|i| i.text().to_string())
            ),
        );
    });
    p.shot(shots, "play_console");

    // click to source: the row's command opens the file at the line
    p.act(2, "a click on a row with a place", |w, r| {
        let cmd = support::link_to(w, "src/main.rs");
        r.ok(cmd.is_some(), "a console row is a link to src/main.rs");
        if let Some(c) = cmd {
            w.write_message(c);
        }
    });
    p.act(6, "the file opened at the line", |w, r| {
        r.ok(
            session(w).docs().active() == Some("src/main.rs"),
            "the click opens the file",
        );
        r.ok(
            studio(w)
                .view
                .focus_line
                .as_ref()
                .is_some_and(|(rel, line)| rel == "src/main.rs" && *line == 1),
            "at that line",
        );
        w.write_message(StudioCommand::ShowConsole);
    });

    // filters: levels and search
    p.act(4, "turn Info off", |w, r| {
        r.ok(
            support::click_level(w, Level::Info),
            "the Info chip is there",
        );
    });
    p.until("Info lines are gone", 15, |w| {
        !studio(w).play_view.filter.level_on(Level::Info)
            && !support::text_on_screen(w, "fixture started")
    });
    p.act(2, "what is left", |w, r| {
        let (v, total) = session(w)
            .play()
            .console()
            .visible(&studio(w).play_view.filter, 500);
        r.ok(
            total > 0 && v.iter().all(|e| e.level != Level::Info),
            format!(
                "with Info off no Info line shows ({total} lines left: warnings, errors, debug)"
            ),
        );
        r.ok(
            support::text_on_screen(w, "low fuel"),
            "the warning is still on screen",
        );
        support::click_level(w, Level::Info);
    });
    p.until("Info is back", 15, |w| {
        support::text_on_screen(w, "fixture started")
    });
    p.act(2, "search", |w, r| {
        r.ok(
            support::set_search(w, "low fuel"),
            "the search field takes text",
        );
    });
    p.until("the search applies", 15, |w| {
        studio(w).play_view.filter.search == "low fuel" && support::console_rows(w) == 1
    });
    p.act(12, "one match", |w, r| {
        let (v, total) = session(w)
            .play()
            .console()
            .visible(&studio(w).play_view.filter, 500);
        r.ok(
            total == 1 && v[0].message.contains("low fuel"),
            format!("the search finds the one line ({total})"),
        );
        r.ok(
            support::console_rows(w) == 1,
            format!("and the page shows one row ({})", support::console_rows(w)),
        );
        w.write_message(StudioCommand::Console(ConsoleCmd::SetSearch(String::new())));
    });
    p.until("the filter is clear", 15, |w| support::console_rows(w) > 3);

    // ---- the Live page -----------------------------------------------------------------------
    p.act(2, "show the Live page", |w, _| {
        w.write_message(StudioCommand::ShowLive);
    });
    p.until("the game's entities are listed", 40, |w| {
        support::live_rows(w) == 3
            && session(w)
                .play()
                .snapshot()
                .is_some_and(|s| s.rows.len() == 3)
    });
    p.act(2, "select Player", |w, r| {
        let names: Vec<_> = session(w)
            .play()
            .snapshot()
            .map(|s| s.rows.iter().filter_map(|r| r.name.clone()).collect())
            .unwrap_or_default();
        r.ok(
            names == ["World", "Player", "Enemy"],
            format!("the Live page lists the game's entities {names:?}"),
        );
        w.write_message(StudioCommand::Live(LiveCmd::Select(Some(2))));
    });
    p.until("the values of Player", 40, |w| {
        session(w).play().entity().is_some_and(|e| e.id == 2)
            && support::text_on_screen(w, "translation: (2, 0.5, 0)")
    });
    p.act(4, "folding", |w, r| {
        r.ok(
            true,
            "the selected entity's live values are on screen (read-only)",
        );
        w.write_message(StudioCommand::Live(LiveCmd::Toggle(1)));
    });
    p.until("World is folded", 15, |w| support::live_rows(w) == 1);
    p.act(2, "unfold", |w, r| {
        r.ok(true, "folding World hides its children");
        w.write_message(StudioCommand::Live(LiveCmd::Toggle(1)));
    });
    p.until("World is open again", 15, |w| support::live_rows(w) == 3);
    p.shot(shots, "play_live");
    p.act(2, "back to the Console", |w, _| {
        w.write_message(StudioCommand::ShowConsole);
    });

    // ---- hot reload --------------------------------------------------------------------------
    {
        let root = root.to_path_buf();
        p.act(2, "save an asset", move |_, _| {
            fs::write(root.join("assets/hot.txt"), "two").expect("hot.txt");
        });
    }
    p.until("the game's reload is confirmed", 40, |w| {
        studio_note(w, "✓ assets/hot.txt reloaded in the game")
    });
    p.act(2, "the confirmation", |w, r| {
        let e = session(w)
            .play()
            .console()
            .iter()
            .rev()
            .find(|e| e.message.starts_with("✓ assets/hot.txt"))
            .cloned();
        r.ok(
            e.as_ref()
                .is_some_and(|e| e.at.as_ref().is_some_and(|a| a.rel == "assets/hot.txt")),
            format!("hot reload: {}", e.map(|e| e.message).unwrap_or_default()),
        );
    });
    // A hosted material saved while the game plays (S6): the same confirmation.
    super::hosted::s6_play(p);
    // Rust source: only a restart helps, and the Studio says so
    {
        let root = root.to_path_buf();
        p.act(2, "change the source", move |_, _| {
            fs::write(root.join("src/main.rs"), format!("{GAME}\n// a change\n")).expect("main.rs");
        });
    }
    p.until("the restart note", 40, |w| {
        studio_note(w, "src/main.rs changed: restart")
    });

    // ---- Restart -----------------------------------------------------------------------------
    p.act(2, "Restart", |w, r| {
        let pid = session(w).play().pid();
        r.ok(pid.is_some(), "the game runs before Restart");
        w.insert_resource(OldPid(pid.unwrap_or(0)));
        w.write_message(StudioCommand::Restart);
    });
    p.until("a new game is running", 400, |w| {
        running(w)
            && session(w)
                .play()
                .pid()
                .is_some_and(|p| p != w.resource::<OldPid>().0)
    });
    p.act(2, "after Restart", |w, r| {
        r.ok(
            !alive(w.resource::<OldPid>().0),
            "Restart ended the old game and started another",
        );
    });

    // ---- Stop, by the palette ----------------------------------------------------------------
    p.act(2, "remember the pid", |w, _| {
        let pid = session(w).play().pid().unwrap_or(0);
        w.insert_resource(OldPid(pid));
    });
    p.palette("Stop the game", "studio.stop", |w, r| {
        r.ok(
            matches!(
                play_state(w),
                PlayState::Stopping | PlayState::Stopped { .. }
            ),
            format!("the palette's Stop ends the game ({:?})", play_state(w)),
        );
    });
    p.until("the game has stopped", 30, |w| !play_state(w).is_active());
    p.act(6, "after Stop", |w, r| {
        r.ok(
            play_state(w)
                == PlayState::Stopped {
                    code: None,
                    by_user: true,
                },
            format!("a stop is a stop, not a crash ({:?})", play_state(w)),
        );
        r.ok(!alive(w.resource::<OldPid>().0), "the process is gone");
        let hs = w.resource::<HostStatus>();
        r.ok(
            hs.get("studio.play").is_some_and(|i| i.text() == "stopped"),
            "the status item says stopped",
        );
        r.ok(studio_note(w, "Game stopped"), "and the console notes it");
    });

    // ---- a crash -----------------------------------------------------------------------------
    {
        let root = root.to_path_buf();
        p.act(2, "make the game crash", move |w, _| {
            fs::write(root.join("crash.flag"), "").expect("crash.flag");
            w.write_message(StudioCommand::Play);
        });
    }
    p.until("the game crashed", 400, |w| {
        matches!(play_state(w), PlayState::Crashed { .. })
    });
    p.act(6, "the crash", |w, r| {
        let PlayState::Crashed {
            code,
            signal,
            summary,
        } = play_state(w)
        else {
            return;
        };
        r.ok(
            code == Some(101) && signal.is_none(),
            format!("a panic is a crash with exit code 101 ({code:?}, signal {signal:?})"),
        );
        r.ok(
            summary.contains("fixture crash on purpose"),
            format!("the crash says why: {summary}"),
        );
        r.ok(
            console_has(w, |e| {
                e.level == Level::Error && e.message.contains("panicked at") && e.at.is_some()
            }),
            "the panic's line names a place in the project (a click opens it)",
        );
        let note = session(w)
            .play()
            .console()
            .iter()
            .rev()
            .find(|e| {
                e.source == prism_studio_core::console::Source::Studio
                    && e.message.starts_with("Game crashed")
            })
            .cloned();
        r.ok(
            note.is_some_and(|n| n.level == Level::Error && n.at.is_some()),
            "an error entry of the Studio carries the crash and the panic's place",
        );
        r.ok(
            w.resource::<HostStatus>()
                .get("studio.play")
                .is_some_and(|i| i.text() == "crashed (exit 101)"),
            "the status item says crashed",
        );
        r.ok(
            session(w).play().pid().is_none(),
            "the game's process is gone",
        );
    });
    p.shot(shots, "play_crashed");

    // ---- a build that fails ------------------------------------------------------------------
    {
        let root = root.to_path_buf();
        p.act(2, "break the game", move |w, _| {
            let _ = fs::remove_file(root.join("crash.flag"));
            fs::write(root.join("src/main.rs"), BROKEN_GAME).expect("main.rs");
            w.write_message(StudioCommand::Play);
        });
    }
    p.until("the build failed", 400, |w| {
        matches!(play_state(w), PlayState::BuildFailed { .. })
    });
    p.act(4, "nothing started", |w, r| {
        r.ok(
            session(w).play().pid().is_none(),
            "a game that does not build is not started",
        );
        r.ok(
            studio_note(w, "Play: the build failed"),
            "and the console says so",
        );
        r.ok(
            session(w).build_state().errors() >= 1,
            "with the errors on the Build page",
        );
    });
    // put the game back and leave nothing running
    {
        let root = root.to_path_buf();
        p.act(2, "fix the game", move |w, _| {
            fs::write(root.join("src/main.rs"), GAME).expect("main.rs");
            w.write_message(StudioCommand::Play);
        });
    }
    p.until("the game runs again", 400, |w| running(w));
    p.act(2, "stop", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.until("stopped", 30, |w| !play_state(w).is_active());
    p.act(4, "nothing left running", |w, r| {
        r.ok(session(w).play().pid().is_none(), "no game is left running");
    });
}

#[derive(Resource)]
struct OldPid(u32);
