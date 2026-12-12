//! The Cargo runner against tiny fixture crates written to a temp dir (no dependencies, so no
//! network). Each test uses its own target dir: a nested `cargo` must not share the lock of the
//! `cargo test` that runs it.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use prism_studio_core::build::{
    BuildEvent, BuildRunner, BuildState, CargoOptions, Level, Outcome, Stream,
};

fn fixture(dir: &Path, main_rs: &str) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), main_rs).unwrap();
}

fn options(dir: &Path, mut o: CargoOptions) -> CargoOptions {
    o.target_dir = Some(dir.join("target-fixture"));
    o
}

fn run_to_end(dir: &Path, o: CargoOptions) -> (Vec<BuildEvent>, BuildState) {
    let handle = BuildRunner::spawn_in(dir, options(dir, o)).unwrap();
    let mut state = BuildState::default();
    let mut events = Vec::new();
    for event in handle.events().iter() {
        state.apply(&event);
        events.push(event);
    }
    (events, state)
}

#[test]
fn a_good_build_streams_progress_artifacts_and_finishes() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "fn main() { println!(\"hi\"); }\n");
    let (events, state) = run_to_end(dir.path(), CargoOptions::build());

    assert!(matches!(events.first(), Some(BuildEvent::Started { .. })));
    assert!(
        matches!(events.last(), Some(BuildEvent::Finished(_))),
        "Finished is last"
    );
    assert!(state.succeeded(), "{:?}", state.finished);
    let done = state.finished.as_ref().unwrap();
    assert_eq!(done.outcome, Outcome::Success);
    assert_eq!(done.exit_code, Some(0));
    assert_eq!(done.build_success, Some(true));
    assert_eq!((done.errors, done.warnings), (0, 0));
    assert!(done.duration > Duration::ZERO);

    let exe = state.executables().next().expect("the binary artifact");
    assert!(exe.is_file(), "{}", exe.display());
    assert_eq!(state.artifacts[0].package, "fixture");
    assert_eq!(state.progress.completed, 1);
    assert_eq!(state.progress.current.as_deref(), Some("fixture"));
    assert!(
        state
            .output
            .iter()
            .any(|(s, l)| *s == Stream::Stderr && l.contains("Compiling fixture")),
        "Cargo's status lines come through as output: {:?}",
        state.output
    );
}

#[test]
fn warnings_have_spans_and_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "fn main() {\n    let unused = 1;\n}\n");
    let (_, state) = run_to_end(dir.path(), CargoOptions::build());
    assert!(state.succeeded());
    assert_eq!(state.warnings(), 1);
    let warning = state
        .diagnostics
        .iter()
        .find(|d| d.level == Level::Warning && !d.is_summary())
        .unwrap();
    assert!(warning.message.contains("unused"), "{}", warning.message);
    let span = warning.primary_span().unwrap();
    assert_eq!((span.file.as_str(), span.line_start), ("src/main.rs", 2));
    assert_eq!(state.finished.as_ref().unwrap().warnings, 1);
}

#[test]
fn a_failing_build_is_data_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "fn main() {\n    let x: u32 = \"no\";\n}\n");
    let (_, state) = run_to_end(dir.path(), CargoOptions::build());

    let done = state.finished.as_ref().unwrap();
    assert_eq!(done.outcome, Outcome::Failed);
    assert_eq!(done.build_success, Some(false));
    assert_ne!(done.exit_code, Some(0));
    assert_eq!(state.errors(), 1);
    assert_eq!(done.errors, 1);
    assert_eq!(state.executables().count(), 0);

    let error = state
        .diagnostics
        .iter()
        .find(|d| d.level == Level::Error && !d.is_summary())
        .unwrap();
    assert_eq!(error.code.as_deref(), Some("E0308"));
    let span = error.primary_span().unwrap();
    assert_eq!(
        (span.file.as_str(), span.line_start, span.column_start),
        ("src/main.rs", 2, 18)
    );
    assert!(span.label.as_deref().unwrap().contains("expected `u32`"));
    let rendered = error.rendered.as_deref().unwrap();
    assert!(
        rendered.contains('\u{1b}'),
        "ANSI colours are kept for a log view"
    );
    assert!(rendered.contains("mismatched types"));
}

#[test]
fn check_reports_the_same_diagnostics_without_a_binary() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "fn main() {\n    let x: u32 = \"no\";\n}\n");
    let (_, state) = run_to_end(dir.path(), CargoOptions::check());
    assert_eq!(state.errors(), 1);
    assert!(state.command_line.iter().any(|a| a == "check"));
}

#[test]
fn run_streams_the_programs_output() {
    let dir = tempfile::tempdir().unwrap();
    fixture(
        dir.path(),
        "fn main() {\n    println!(\"hello {}\", std::env::args().nth(1).unwrap());\n    eprintln!(\"to stderr\");\n}\n",
    );
    let mut o = CargoOptions::run();
    o.program_args = vec!["prism".into()];
    let (_, state) = run_to_end(dir.path(), o);
    assert!(state.succeeded(), "{:?}", state.finished);
    assert!(
        state
            .output
            .contains(&(Stream::Stdout, "hello prism".to_string())),
        "{:?}",
        state.output
    );
    assert!(
        state
            .output
            .contains(&(Stream::Stderr, "to stderr".to_string()))
    );
}

#[test]
fn a_nonzero_exit_of_the_program_is_a_failed_run_with_a_good_build() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "fn main() { std::process::exit(3); }\n");
    let (_, state) = run_to_end(dir.path(), CargoOptions::run());
    let done = state.finished.unwrap();
    assert_eq!(done.outcome, Outcome::Failed);
    assert_eq!(done.build_success, Some(true), "the build part worked");
    assert_eq!(done.exit_code, Some(3));
}

#[test]
fn cancel_stops_cargo_and_the_game_it_started() {
    let dir = tempfile::tempdir().unwrap();
    fixture(
        dir.path(),
        "fn main() {\n    println!(\"started\");\n    std::thread::sleep(std::time::Duration::from_secs(120));\n}\n",
    );
    let handle =
        BuildRunner::spawn_in(dir.path(), options(dir.path(), CargoOptions::run())).unwrap();
    // wait until the game is running
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match handle.events().recv_timeout(Duration::from_secs(1)) {
            Ok(BuildEvent::Output { line, .. }) if line == "started" => break,
            Ok(BuildEvent::Finished(f)) => panic!("finished early: {f:?}"),
            _ => assert!(Instant::now() < deadline, "the game never started"),
        }
    }
    let t = Instant::now();
    handle.cancel();
    let state = handle.wait();
    let done = state.finished.unwrap();
    assert_eq!(done.outcome, Outcome::Cancelled);
    assert!(
        t.elapsed() < Duration::from_secs(10),
        "took {:?}",
        t.elapsed()
    );
}

#[test]
fn dropping_the_handle_stops_a_running_build() {
    let dir = tempfile::tempdir().unwrap();
    fixture(
        dir.path(),
        "fn main() {\n    println!(\"started\");\n    std::thread::sleep(std::time::Duration::from_secs(120));\n}\n",
    );
    let handle =
        BuildRunner::spawn_in(dir.path(), options(dir.path(), CargoOptions::run())).unwrap();
    loop {
        if let Ok(BuildEvent::Output { line, .. }) =
            handle.events().recv_timeout(Duration::from_secs(120))
            && line == "started"
        {
            break;
        }
    }
    let t = Instant::now();
    drop(handle);
    assert!(
        t.elapsed() < Duration::from_secs(10),
        "took {:?}",
        t.elapsed()
    );
}

#[test]
fn a_missing_cargo_is_an_io_error_not_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let mut o = CargoOptions::build();
    o.cargo = Some("/nonexistent/cargo".into());
    assert!(BuildRunner::spawn_in(dir.path(), o).is_err());
}

#[test]
fn the_unit_graph_gives_the_total_and_a_good_build_remembers_it() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path(), "fn main() {}\n");
    fs::create_dir(dir.path().join(".prism")).unwrap();
    let (_, state) = run_to_end(dir.path(), CargoOptions::build());
    assert!(state.succeeded());
    assert_eq!(state.progress.total, Some(1), "{:?}", state.progress);
    assert_eq!(state.progress.fraction(), Some(1.0));
    assert_eq!(state.progress.expected, None, "no previous build yet");
    let saved = fs::read_to_string(dir.path().join(".prism/build_totals.json")).unwrap();
    assert!(saved.contains("\"total\": 1"), "{saved}");
    // the second build knows how long the first took
    let (_, again) = run_to_end(dir.path(), CargoOptions::build());
    assert!(again.progress.expected.is_some(), "{:?}", again.progress);
}
