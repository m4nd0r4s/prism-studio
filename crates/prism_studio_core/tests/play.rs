//! Play against a real process: the fixture game, launched the way the Studio launches a game.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use prism_slp::Level;
use prism_studio_core::Waker;
use prism_studio_core::console::{Filter, Source};
use prism_studio_core::play::{
    ChangeClass, Play, PlayChange, PlayMode, PlayOptions, PlayState, ReloadOutcome,
};
use serde_json::json;

const GAME: &str = env!("CARGO_BIN_EXE_slp_fixture_game");

fn play(dir: &Path) -> Play {
    Play::new(dir, &[], Waker::new(|| {}))
}

fn options(dir: &Path, link: bool) -> PlayOptions {
    PlayOptions {
        standalone: false,
        exe: GAME.into(),
        cwd: dir.to_path_buf(),
        env: if link {
            vec![]
        } else {
            vec![("FIXTURE_NO_LINK".into(), "1".into())]
        },
        expect_link: link,
    }
}

/// Polls until `done` holds; gives every change to `each`.
fn until(p: &mut Play, secs: u64, mut done: impl FnMut(&Play) -> bool, each: &mut Vec<PlayChange>) {
    let t = Instant::now();
    loop {
        each.push(p.poll());
        if done(&*p) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(secs),
            "timed out; state {:?}",
            p.state()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Polls until a hot-reload note arrives and returns it.
fn next_note(p: &mut Play, secs: u64) -> prism_studio_core::play::ReloadNote {
    let t = Instant::now();
    loop {
        if let Some(n) = p.poll().notes.into_iter().next() {
            return n;
        }
        assert!(
            t.elapsed() < Duration::from_secs(secs),
            "no note; state {:?}",
            p.state()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn running(p: &Play) -> bool {
    matches!(p.state(), PlayState::Running { linked: true })
}

fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc_kill(pid as i32, 0) == 0 }
}

unsafe extern "C" {
    #[link_name = "kill"]
    fn libc_kill(pid: i32, sig: i32) -> i32;
}

#[test]
fn a_game_is_launched_linked_and_its_logs_arrive_as_events() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = play(dir.path());
    p.begin_build();
    p.launch(options(dir.path(), true)).unwrap();
    assert_eq!(*p.state(), PlayState::Starting);
    let mut changes = Vec::new();
    until(&mut p, 30, running, &mut changes);
    let h = p.hello().unwrap();
    assert_eq!(
        (h.game.as_str(), h.slp, h.pid),
        ("fixture", 1, p.pid().unwrap())
    );
    assert!(p.timings().total.is_some() && p.timings().spawn_to_hello.is_some());
    // structured events, the raw output, and the profiler
    until(
        &mut p,
        20,
        |p| {
            let (v, _) = p.console().visible(&Filter::default(), 100);
            v.iter().any(|e| e.message == "fixture started")
                && v.iter().any(|e| e.message.contains("low fuel"))
                && p.profile().is_some()
        },
        &mut changes,
    );
    let (v, _) = p.console().visible(
        &Filter {
            levels: [true; 5],
            ..Filter::default()
        },
        200,
    );
    let started = v.iter().find(|e| e.message == "fixture started").unwrap();
    assert_eq!((started.source, started.level), (Source::Game, Level::Info));
    assert!(
        v.iter()
            .any(|e| e.source == Source::Stdout && e.message.contains("hello from stdout"))
    );
    // stderr alone is not a warning: the line is plain output
    assert!(v.iter().any(|e| e.source == Source::Stderr
        && e.level == Level::Info
        && e.message.contains("warning on stderr")));
    assert!(
        v.iter()
            .any(|e| e.source == Source::Studio && e.message.contains("Linked: fixture"))
    );
    assert!(p.profile().unwrap().fps > 0.0);
    assert!(!p.history().is_empty());
    assert!(changes.iter().any(|c| c.profile) && changes.iter().any(|c| c.console && c.state));
    // the latency of an event that is made after the link is up
    until(
        &mut p,
        10,
        |p| p.timings().log_latency_count > 0,
        &mut changes,
    );
    assert!(
        p.timings().log_latency_mean_ms.unwrap() < 1000.0,
        "{:?}",
        p.timings()
    );
    // stop: a user's stop is not a crash, and the process is gone
    let pid = p.pid().unwrap();
    p.stop();
    assert_eq!(*p.state(), PlayState::Stopping);
    until(&mut p, 10, |p| !p.state().is_active(), &mut changes);
    assert_eq!(
        *p.state(),
        PlayState::Stopped {
            code: None,
            by_user: true
        }
    );
    assert!(!alive(pid));
    assert!(p.pid().is_none());
}

#[test]
fn a_crash_is_a_crash_with_the_panic_and_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("crash.flag"), "").unwrap();
    let mut p = play(dir.path());
    p.begin_build();
    p.launch(options(dir.path(), true)).unwrap();
    let mut changes = Vec::new();
    until(
        &mut p,
        30,
        |p| matches!(p.state(), PlayState::Crashed { .. }),
        &mut changes,
    );
    let PlayState::Crashed {
        code,
        signal,
        summary,
    } = p.state().clone()
    else {
        unreachable!()
    };
    assert_eq!((code, signal), (Some(101), None));
    assert!(summary.contains("fixture crash on purpose"), "{summary}");
    assert!(summary.contains("exit code 101"));
    let (v, _) = p.console().visible(
        &Filter {
            levels: [true; 5],
            ..Filter::default()
        },
        200,
    );
    let note = v.iter().rev().find(|e| e.source == Source::Studio).unwrap();
    assert_eq!(note.level, Level::Error);
    assert!(note.message.starts_with("Game crashed"));
    assert!(
        v.iter()
            .any(|e| e.level == Level::Error && e.message.contains("panicked at"))
    );
    // Restart after a crash is just Play again
    fs::remove_file(dir.path().join("crash.flag")).unwrap();
    p.begin_build();
    p.launch(options(dir.path(), true)).unwrap();
    until(&mut p, 30, running, &mut changes);
    p.shutdown();
}

#[test]
fn a_signal_is_reported_as_one() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("abort.flag"), "").unwrap();
    let mut p = play(dir.path());
    p.launch(options(dir.path(), true)).unwrap();
    let mut changes = Vec::new();
    until(
        &mut p,
        30,
        |p| matches!(p.state(), PlayState::Crashed { .. }),
        &mut changes,
    );
    let PlayState::Crashed { code, signal, .. } = p.state().clone() else {
        unreachable!()
    };
    assert_eq!((code, signal), (None, Some(6)));
    assert_eq!(p.state().label(), "crashed (signal 6)");
}

#[test]
fn a_game_without_the_link_runs_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = play(dir.path());
    p.launch(options(dir.path(), false)).unwrap();
    assert_eq!(*p.state(), PlayState::Running { linked: false });
    let mut changes = Vec::new();
    until(
        &mut p,
        20,
        |p| {
            p.console()
                .iter()
                .any(|e| e.message.contains("hello from stdout"))
        },
        &mut changes,
    );
    assert!(p.hello().is_none());
    assert!(p.console().iter().any(|e| e.source == Source::Studio
        && e.level == Level::Warn
        && e.message.contains("without the Studio link")));
    p.stop();
    until(&mut p, 10, |p| !p.state().is_active(), &mut changes);
}

#[test]
fn a_saved_asset_is_confirmed_when_the_game_reloads_it_and_flagged_when_not() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("assets/hot.txt"), "one").unwrap();
    let mut p = play(dir.path());
    p.set_reload_timeout(Duration::from_millis(1500));
    p.launch(options(dir.path(), true)).unwrap();
    let mut changes = Vec::new();
    until(&mut p, 30, running, &mut changes);
    // a file the game watches: the confirmation carries how long the reload took
    std::thread::sleep(Duration::from_millis(1100)); // the file system's mtime granularity
    p.note_changed("assets/hot.txt", ChangeClass::Asset);
    fs::write(dir.path().join("assets/hot.txt"), "two").unwrap();
    let note = next_note(&mut p, 10);
    assert_eq!(note.rel, "assets/hot.txt");
    assert!(
        matches!(note.outcome, ReloadOutcome::Reloaded { ms } if ms < 3000),
        "{note:?}"
    );
    assert!(
        p.console()
            .iter()
            .any(|e| e.source == Source::Studio
                && e.message.starts_with("✓ assets/hot.txt reloaded"))
    );
    // a file the game does not watch is flagged after the timeout
    p.note_changed("assets/other.txt", ChangeClass::Asset);
    let note = next_note(&mut p, 10);
    assert_eq!(
        note,
        prism_studio_core::play::ReloadNote {
            rel: "assets/other.txt".into(),
            outcome: ReloadOutcome::NotSeen,
            report: None,
        }
    );
    // Rust source needs a restart, said once
    let first = p.note_changed("src/main.rs", ChangeClass::Rust);
    assert_eq!(first.map(|n| n.outcome), Some(ReloadOutcome::NeedsRestart));
    assert!(p.note_changed("src/main.rs", ChangeClass::Rust).is_none());
    p.shutdown();
}

#[test]
fn the_world_is_asked_for_only_while_the_live_page_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = play(dir.path());
    p.launch(options(dir.path(), true)).unwrap();
    let mut changes = Vec::new();
    until(&mut p, 30, running, &mut changes);
    let t = Instant::now();
    until(
        &mut p,
        5,
        |_| t.elapsed() > Duration::from_millis(1300),
        &mut changes,
    );
    assert!(p.snapshot().is_none(), "nobody asked for the world");
    p.set_live_wanted(true);
    p.set_details_wanted(true);
    p.select_entity(Some(2));
    until(
        &mut p,
        10,
        |p| p.snapshot().is_some() && p.entity().is_some(),
        &mut changes,
    );
    let s = p.snapshot().unwrap();
    assert_eq!(s.total, 3);
    assert_eq!(s.rows[1].name.as_deref(), Some("Player"));
    assert_eq!(s.rows[1].parent, Some(1));
    assert_eq!(
        s.rows[1].origin.as_ref().map(|o| o.id.as_str()),
        Some("player"),
        "a row says which scene entity it came from"
    );
    let e = p.entity().unwrap();
    assert_eq!((e.id, e.name.as_deref()), (2, Some("Player")));
    assert_eq!(e.components[0].name, "Transform");
    assert_eq!(
        e.components[0].value.as_ref().unwrap()["translation"][0],
        2.0
    );
    // another selection drops the old values at once and fills in the new ones
    p.select_entity(Some(3));
    assert!(p.entity().is_none());
    until(
        &mut p,
        10,
        |p| p.entity().is_some_and(|e| e.id == 3),
        &mut changes,
    );
    p.shutdown();
}

#[test]
fn the_hierarchy_follows_spawns_and_details_edits_reach_the_game() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = play(dir.path());
    p.launch(options(dir.path(), true)).unwrap();
    let mut changes = Vec::new();
    until(&mut p, 30, running, &mut changes);
    p.set_live_wanted(true);
    p.set_details_wanted(true);
    p.select_entity(Some(2));
    until(
        &mut p,
        10,
        |p| p.snapshot().is_some_and(|s| s.rows.len() == 3) && p.entity().is_some(),
        &mut changes,
    );
    // a spawn made by code arrives as a diff and has no origin
    std::fs::write(dir.path().join("spawn.flag"), "").unwrap();
    until(
        &mut p,
        10,
        |p| p.snapshot().is_some_and(|s| s.rows.len() == 4),
        &mut changes,
    );
    let bullet = p
        .snapshot()
        .unwrap()
        .rows
        .iter()
        .find(|r| r.id == 4)
        .cloned()
        .unwrap();
    assert_eq!(bullet.name.as_deref(), Some("Bullet 1"));
    assert!(
        bullet.origin.is_none(),
        "spawned by code: no document counterpart"
    );
    std::fs::remove_file(dir.path().join("spawn.flag")).unwrap();
    until(
        &mut p,
        10,
        |p| p.snapshot().is_some_and(|s| s.rows.len() == 3),
        &mut changes,
    );
    // a live edit is written to the game, shows in its values, and sits in the change set
    let transform = "bevy_transform::components::transform::Transform";
    assert!(p.live_edit(2, "Transform", transform, ".translation.x", json!(7.5)));
    assert!(p.live_edit(2, "Transform", transform, ".translation.x", json!(9.0)));
    assert_eq!(p.live_changes().len(), 1, "one field, one entry");
    let c = &p.live_changes()[0];
    assert_eq!(
        (c.start.clone(), c.current.clone()),
        (json!(2.0), json!(9.0))
    );
    assert_eq!(c.origin.as_ref().map(|o| o.id.as_str()), Some("player"));
    until(
        &mut p,
        20,
        |p| {
            p.entity()
                .is_some_and(|e| e.components[0].value.as_ref().unwrap()["translation"][0] == 9.0)
        },
        &mut changes,
    );
    // reverting writes the start value back
    p.revert_live(0);
    assert!(p.live_changes().is_empty());
    until(
        &mut p,
        20,
        |p| {
            p.entity()
                .is_some_and(|e| e.components[0].value.as_ref().unwrap()["translation"][0] == 2.0)
        },
        &mut changes,
    );
    p.shutdown();
}

#[cfg(unix)]
#[test]
fn a_game_whose_studio_is_gone_ends_itself() {
    // the Studio's pid is passed in the environment; a game whose parent is another process (the
    // Studio crashed and the game was adopted) ends itself within a few seconds
    let dir = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new(GAME)
        .current_dir(dir.path())
        .env(prism_slp::ENV_PORT, prism_slp::free_port().to_string())
        .env(prism_slp::ENV_TOKEN, "token")
        .env(prism_slp::ENV_PARENT, "1")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // the Studio read the game's output: with it gone, nobody does, and writing there fails
    drop(child.stderr.take());
    let t = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if t.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            panic!("the orphaned game kept running");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success());
}

#[test]
fn pause_resume_and_step_go_to_a_linked_game_and_only_to_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = play(dir.path());
    assert!(!p.can_control(), "nothing runs");
    p.toggle_pause();
    p.launch(options(dir.path(), true)).unwrap();
    let mut each = Vec::new();
    until(&mut p, 20, |p| p.hello().is_some(), &mut each);
    assert!(p.can_control(), "a linked game that answers play.control");
    p.toggle_pause();
    until(&mut p, 5, Play::paused, &mut each);
    p.step();
    until(&mut p, 5, |p| p.paused(), &mut each);
    p.toggle_pause();
    until(&mut p, 5, |p| !p.paused(), &mut each);
    p.stop();
    until(&mut p, 10, |p| !p.state().has_process(), &mut each);
    assert!(!p.paused(), "an ended game is not paused");

    // a game without the link cannot be controlled
    let mut q = play(dir.path());
    q.launch(options(dir.path(), false)).unwrap();
    assert!(!q.can_control());
    q.stop();
    until(&mut q, 10, |p| !p.state().has_process(), &mut each);
}

#[test]
fn run_standalone_launches_without_the_studio_variables_and_play_with_them() {
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("env.txt");
    for standalone in [true, false] {
        let mut p = play(dir.path());
        let mut o = options(dir.path(), !standalone);
        o.standalone = standalone;
        o.env
            .push(("FIXTURE_ENV_DUMP".into(), dump.display().to_string()));
        let _ = fs::remove_file(&dump);
        p.launch(o).unwrap();
        let mut changes = Vec::new();
        until(&mut p, 20, |_| dump.exists(), &mut changes);
        let text = fs::read_to_string(&dump).unwrap();
        assert_eq!(
            p.mode(),
            if standalone {
                PlayMode::Standalone
            } else {
                PlayMode::Debug
            }
        );
        if standalone {
            // no link, no embed, no debugger: the game as it ships
            for k in ["PRISM_STUDIO", "PRISM_EMBED", "PRISM_STUDIO_GOBO_DEBUG"] {
                assert!(text.contains(&format!("{k}=false")), "{k} leaked: {text}");
            }
        } else {
            assert!(text.contains("PRISM_STUDIO=true"), "{text}");
            assert!(text.contains("PRISM_STUDIO_GOBO_DEBUG=true"), "{text}");
        }
        p.stop();
        until(&mut p, 10, |p| !p.state().is_active(), &mut changes);
    }
}

/// A process the game leaves behind keeps the game's output open: Stop must not wait for it (the Studio
/// froze until it ended).
#[cfg(unix)]
#[test]
fn stop_does_not_wait_for_a_process_the_game_left_behind() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("game.sh");
    // `set -m`: the job has its own process group, so the Studio's signal does not reach it
    std::fs::write(
        &exe,
        "#!/bin/sh\nset -m\nsleep 15 &\necho ready\nexec sleep 30\n",
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut p = play(dir.path());
    let mut o = options(dir.path(), false);
    o.exe = exe;
    p.launch(o).unwrap();
    let mut each = Vec::new();
    until(
        &mut p,
        10,
        |p| {
            p.console()
                .tail_text(20)
                .iter()
                .any(|l| l.contains("ready"))
        },
        &mut each,
    );
    let t = std::time::Instant::now();
    p.stop();
    until(&mut p, 10, |p| !p.state().is_active(), &mut each);
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}
