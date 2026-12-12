//! Play as the Studio drives it: a real project, a real `cargo build`, the game as a process.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use prism_studio_core::play::PlayState;
use prism_studio_core::session::{Session, SessionEvent};

const GAME_SOURCE: &str = include_str!("support/fixture_game.rs");

fn slp_path() -> String {
    format!("{}/../prism_slp", env!("CARGO_MANIFEST_DIR"))
}

fn project(root: &Path, feature: bool, source: &str) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("Prism.toml"),
        "format = 1\n[project]\nname = \"fixture_game\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.toml"),
        format!(
            "[package]\nname = \"fixture_game\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[dependencies]\nprism_slp = {{ path = \"{}\" }}\nserde_json = \"1\"\n\n{}[workspace]\n",
            slp_path(),
            if feature { "[features]\nstudio = []\n\n" } else { "" }
        ),
    )
    .unwrap();
    fs::write(root.join("src/main.rs"), source).unwrap();
}

fn target() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/play_fixture")
}

fn open(root: &Path) -> Session {
    let mut s = Session::open(root, None).unwrap();
    s.set_target_dir(Some(target()));
    s
}

fn until(s: &mut Session, secs: u64, mut done: impl FnMut(&Session) -> bool) -> Vec<SessionEvent> {
    let t = Instant::now();
    let mut all = Vec::new();
    loop {
        all.extend(s.poll());
        if done(s) {
            return all;
        }
        assert!(
            t.elapsed() < Duration::from_secs(secs),
            "timed out; play is {:?}",
            s.play().state()
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn play_builds_with_the_feature_launches_links_stops_and_restarts() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), true, GAME_SOURCE);
    let mut s = open(dir.path());
    s.start_play().unwrap();
    assert_eq!(*s.play().state(), PlayState::Building);
    // building, then the process, then the hello
    let events = until(&mut s, 180, |s| {
        matches!(s.play().state(), PlayState::Running { linked: true })
    });
    assert!(
        s.build_state()
            .command_line
            .join(" ")
            .contains("--features studio"),
        "{:?}",
        s.build_state().command_line
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SessionEvent::Play(c) if c.state))
    );
    let t = s.play().timings();
    assert!(t.build.is_some() && t.total.is_some());
    assert!(t.total.unwrap() >= t.spawn_to_hello.unwrap());
    let first = s.play().pid().unwrap();
    // Restart: stop, then build again (nothing to compile) and start
    s.restart_play().unwrap();
    until(&mut s, 180, |s| {
        matches!(s.play().state(), PlayState::Running { linked: true })
            && s.play().pid() != Some(first)
    });
    // Stop kills it
    s.stop_play();
    until(&mut s, 20, |s| !s.play().state().is_active());
    assert_eq!(
        *s.play().state(),
        PlayState::Stopped {
            code: None,
            by_user: true
        }
    );
}

#[test]
fn a_project_without_the_feature_runs_unlinked_and_a_broken_one_never_starts() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), false, GAME_SOURCE);
    let mut s = open(dir.path());
    s.start_play().unwrap();
    until(&mut s, 180, |s| {
        matches!(s.play().state(), PlayState::Running { .. })
    });
    assert!(
        !s.build_state()
            .command_line
            .join(" ")
            .contains("--features")
    );
    assert_eq!(*s.play().state(), PlayState::Running { linked: false });
    s.stop_play();
    until(&mut s, 20, |s| !s.play().state().is_active());

    // a type error: the build fails, nothing starts, and the editor is as it was
    fs::write(
        dir.path().join("src/main.rs"),
        "fn main() { let x: i32 = \"no\"; }\n",
    )
    .unwrap();
    s.start_play().unwrap();
    until(&mut s, 180, |s| {
        matches!(s.play().state(), PlayState::BuildFailed { .. })
    });
    assert!(
        matches!(s.play().state(), PlayState::BuildFailed { cancelled: false, errors } if *errors >= 1)
    );
    assert!(s.play().pid().is_none());
    // the earlier good build is still there to play
    let good = s.last_good_build().expect("the first build was good");
    assert!(good.exe.is_file() && !good.linked);
    s.play_last_good().unwrap();
    until(&mut s, 30, |s| {
        matches!(s.play().state(), PlayState::Running { .. })
    });
    s.stop_play();
    until(&mut s, 20, |s| !s.play().state().is_active());
    assert!(
        s.play()
            .console()
            .iter()
            .any(|e| e.message.contains("the game was not started"))
    );
}

#[test]
fn stop_during_the_build_cancels_it() {
    let dir = tempfile::tempdir().unwrap();
    // a build script that sleeps keeps Cargo busy long enough to cancel it
    project(dir.path(), true, GAME_SOURCE);
    fs::write(
        dir.path().join("build.rs"),
        "fn main() { std::thread::sleep(std::time::Duration::from_secs(30)); }\n",
    )
    .unwrap();
    let mut s = open(dir.path());
    s.start_play().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    s.stop_play();
    until(&mut s, 60, |s| {
        matches!(s.play().state(), PlayState::BuildFailed { .. })
    });
    assert!(matches!(
        s.play().state(),
        PlayState::BuildFailed {
            cancelled: true,
            ..
        }
    ));
}

#[test]
fn saving_files_while_the_game_runs_is_tracked_by_the_session() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path(), true, GAME_SOURCE);
    fs::create_dir_all(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("assets/hot.txt"), "one").unwrap();
    let mut s = open(dir.path());
    s.start_play().unwrap();
    until(&mut s, 180, |s| {
        matches!(s.play().state(), PlayState::Running { linked: true })
    });
    // a file of an asset root: the watcher sees the save, the game reloads it, the Studio confirms
    std::thread::sleep(Duration::from_millis(1200));
    fs::write(dir.path().join("assets/hot.txt"), "two").unwrap();
    let t = Instant::now();
    let mut reloaded = None;
    while reloaded.is_none() && t.elapsed() < Duration::from_secs(20) {
        for e in s.poll() {
            if let SessionEvent::Play(c) = e {
                reloaded = reloaded.or(c.notes.into_iter().find(|n| n.rel == "assets/hot.txt"));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let note = reloaded.expect("the game's reload of assets/hot.txt was confirmed");
    assert!(
        matches!(
            note.outcome,
            prism_studio_core::play::ReloadOutcome::Reloaded { .. }
        ),
        "{note:?}"
    );
    // a Rust file changed: restart needed, said at once
    fs::write(
        dir.path().join("src/main.rs"),
        format!("{GAME_SOURCE}\n// edited\n"),
    )
    .unwrap();
    let t = Instant::now();
    let mut restart_note = false;
    while !restart_note && t.elapsed() < Duration::from_secs(20) {
        for e in s.poll() {
            if let SessionEvent::Play(c) = e {
                restart_note |= c.notes.iter().any(|n| n.rel == "src/main.rs");
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(restart_note, "no restart note for a changed Rust file");
    s.stop_play();
    until(&mut s, 20, |s| !s.play().state().is_active());
}
