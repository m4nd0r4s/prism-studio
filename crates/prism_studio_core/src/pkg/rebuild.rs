//! Rebuilding the game after its runtime packages changed (K3).
//!
//! An install, a removal or an update of a runtime package rewrites the generated
//! `prism_packages` crate ([`super::native`]); the game then has to be compiled again, and its
//! type registry dumped again so that the package's reflected components show in Add Component
//! and Properties (`.prism/schema/game.json`). The Studio does that with its own build panel
//! (`Session::rebuild_for_packages`); this is the blocking version the CLI uses.
//!
//! Compile errors in a package's crate are **attributed** to the package: the diagnostic carries
//! `owner = "prism.tween-extras"` and the build panel says so ([`describe`]).

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use super::native::native_packages;
use crate::build::{Artifact, BuildRunner, BuildState, CargoOptions, Diagnostic, Outcome};
use crate::project::Project;
use crate::session::link_feature;

/// Cargo package name → the Prism package that ships it, for the project's runtime packages.
pub fn owners(project: &Project) -> Vec<(String, String)> {
    native_packages(project.packages())
        .map(|v| v.into_iter().map(|p| (p.crate_name, p.id)).collect())
        .unwrap_or_default()
}

/// `cargo build` as Play does it (the same features, so the two share their artifacts), with the
/// runtime packages' crates attributed.
pub fn cargo_options(project: &Project, target_dir: Option<PathBuf>) -> CargoOptions {
    let mut o = CargoOptions::build();
    o.features.extend(link_feature(project));
    o.target_dir = target_dir;
    o.owners = owners(project);
    o
}

/// The first line of a diagnostic, with the package it belongs to when it is a runtime package's:
/// `error[E0308] in package prism.tween-extras (crate prism_tween_extras): mismatched types`.
pub fn describe(d: &Diagnostic) -> String {
    let head = match &d.code {
        Some(c) => format!("{}[{c}]", d.level_word()),
        None => d.level_word().to_string(),
    };
    match &d.owner {
        Some(id) => format!(
            "{head} in package {id} (crate {}): {}",
            d.package.as_deref().unwrap_or("?"),
            d.message
        ),
        None => format!("{head}: {}", d.message),
    }
}

/// The binary a build made (the project's own package first).
pub fn executable(project: &Project, state: &BuildState) -> Option<PathBuf> {
    let name = std::fs::read_to_string(project.cargo_toml())
        .ok()
        .and_then(|t| t.parse::<toml_edit::DocumentMut>().ok())
        .and_then(|d| d.get("package")?.get("name")?.as_str().map(str::to_string))
        .unwrap_or_else(|| project.manifest().project.name.clone());
    let bins: Vec<&Artifact> = state
        .artifacts
        .iter()
        .filter(|a| a.executable.is_some() && a.kinds.iter().any(|k| k == "bin"))
        .collect();
    bins.iter()
        .find(|a| a.package == name || a.target == name)
        .or_else(|| bins.first())
        .and_then(|a| a.executable.clone())
}

/// What a rebuild did.
#[derive(Debug, Default)]
pub struct Rebuilt {
    pub ok: bool,
    /// One line per error, attributed ([`describe`]).
    pub errors: Vec<String>,
    pub exe: Option<PathBuf>,
    /// The number of types the schema dump wrote (`None`: it did not run).
    pub schema_types: Option<usize>,
}

/// Compiles the game and dumps its schema; returns when both are done.
pub fn rebuild(project: &Project, target_dir: Option<PathBuf>) -> io::Result<Rebuilt> {
    let handle = BuildRunner::spawn(project, cargo_options(project, target_dir))?;
    let state = handle.wait();
    let mut out = Rebuilt::default();
    if state.finished.as_ref().map(|f| f.outcome) != Some(Outcome::Success) {
        out.errors = state
            .diagnostics
            .iter()
            .filter(|d| matches!(d.level_word(), "error") && !d.is_summary())
            .map(describe)
            .collect();
        return Ok(out);
    }
    out.ok = true;
    out.exe = executable(project, &state);
    if let Some(exe) = &out.exe {
        out.schema_types =
            dump_schema(project.root(), &project.schema_dir().join("game.json"), exe);
    }
    Ok(out)
}

/// The game's component types as Details reads them (`prism_scene::game_types`), in the schema folder.
pub const GAME_TYPES_FILE: &str = "types.ron";

/// The most a schema dump may take. It is a moment; a game that does not know `PRISM_DUMP_SCHEMA` (no
/// `StudioLink`) plays instead, and would stay open beside the real one.
const DUMP_LIMIT: Duration = Duration::from_secs(60);

/// Waits for `child` to end, and kills it after `limit`. Whether it ended by itself, with success.
fn ended_well(mut child: Child, limit: Duration) -> bool {
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if t.elapsed() < limit => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Runs the game with `PRISM_DUMP_SCHEMA` (no window, a moment): the type registry as BRP's
/// `registry.schema`, to `file`. The number of types, or `None` if it failed.
pub fn dump_schema(root: &Path, file: &Path, exe: &Path) -> Option<usize> {
    let dir = file.parent()?;
    std::fs::create_dir_all(dir).ok()?;
    let tmp = file.with_extension("json.tmp");
    let ok = std::process::Command::new(exe)
        .current_dir(root)
        .env(prism_slp::ENV_DUMP_SCHEMA, &tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok_and(|child| ended_well(child, DUMP_LIMIT));
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    let types = std::fs::read(&tmp)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.as_object().map(|o| o.len()));
    std::fs::rename(&tmp, file).ok()?;
    // the same for Details; a game with an older link writes none, and an old file would lie
    let game_types = dir.join(GAME_TYPES_FILE);
    if std::fs::rename(prism_slp::types_file(&tmp), &game_types).is_err() {
        let _ = std::fs::remove_file(&game_types);
    }
    types
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_game_that_never_ends_its_dump_is_killed() {
        let run = |cmd: &str| {
            std::process::Command::new("/bin/sh")
                .args(["-c", cmd])
                .spawn()
                .unwrap()
        };
        assert!(ended_well(run("exit 0"), Duration::from_secs(10)));
        assert!(!ended_well(run("exit 3"), Duration::from_secs(10)));
        let t = Instant::now();
        assert!(!ended_well(
            run("exec sleep 30"),
            Duration::from_millis(200)
        ));
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}
