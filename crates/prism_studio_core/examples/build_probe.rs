//! Diagnostic: runs the Studio's Play (`debug`) or Run Standalone (`standalone`) build on a project,
//! exactly as the Session starts it (same Cargo arguments, same environment handling), and says
//! how much of it Cargo rebuilt. A second run with nothing changed must rebuild nothing.
//!
//! `cargo run -p prism_studio_core --example build_probe -- <project> [debug|standalone|check]`

use std::path::PathBuf;
use std::time::Instant;

use prism_studio_core::build::{BuildRunner, BuildState, CargoOptions};

fn main() {
    let mut args = std::env::args().skip(1);
    let project = PathBuf::from(args.next().expect("usage: build_probe <project> [mode]"));
    let mode = args.next().unwrap_or_else(|| "debug".into());
    let mut o = CargoOptions::build();
    match mode.as_str() {
        "debug" => o.features.push("studio".into()),
        "standalone" => o.profile = Some("release".into()),
        "check" => o = CargoOptions::check(),
        other => panic!("unknown mode {other}"),
    }
    let started = Instant::now();
    let handle = BuildRunner::spawn_in(&project, o).expect("cargo starts");
    let mut state = BuildState::default();
    for event in handle.events().iter() {
        state.apply(&event);
    }
    let total = state.artifacts.len();
    let rebuilt: Vec<&str> = state
        .artifacts
        .iter()
        .filter(|a| !a.fresh)
        .map(|a| a.package.as_str())
        .collect();
    println!(
        "{mode}: {:.1}s, {total} units, {} rebuilt: {}",
        started.elapsed().as_secs_f32(),
        rebuilt.len(),
        rebuilt.join(" ")
    );
}
