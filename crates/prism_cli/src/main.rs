//! The `prism` command line (proposal §4.1: `new`, `check`, later `build`, `test`, `merge`, `diff`),
//! a thin shell over `prism_studio_core`.
//!
//! Exit codes: `0` ok, `1` `prism check` found problems, `2` the command could not run (bad
//! arguments, the target exists, an I/O error). With `--json` the result is one JSON object on
//! stdout, for CI and for the Studio.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod export;
mod pkg;

use clap::{Parser, Subcommand};
use prism_studio_core::Project;
use prism_studio_core::check::{CheckReport, check_path};
use prism_studio_core::kind::KindRegistry;
use prism_studio_core::repair::{self, FixReport};
use prism_studio_core::scaffold::{NewProject, create_project, name_from_dir};
use serde::Serialize;

#[derive(Parser)]
#[command(name = "prism", version, about = "Prism Studio's command line")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a minimal project: Prism.toml, a Cargo package, assets/ and a catalog.
    New {
        /// The directory to create (it may exist if it holds none of the files).
        dir: PathBuf,
        /// The package and project name (default: the directory name, made valid).
        #[arg(long)]
        name: Option<String>,
        /// Depend on a local checkout of the `bevy_prism` crate instead of the published version.
        #[arg(long, value_name = "DIR")]
        prism_path: Option<PathBuf>,
        /// A local checkout of Gobo (the folder with `bevy/bevy_gobo` and `crates/gobo`): the
        /// Cargo.toml gets the `[patch.crates-io]` lines that runtime packages need.
        #[arg(long, value_name = "DIR")]
        gobo_path: Option<PathBuf>,
        /// Start from a template (`prism templates` lists them) instead of an empty project. The
        /// checkouts it depends on are `--prism-path` / `--gobo-path`, or the sibling `../prism` and `../gobo`.
        #[arg(long, value_name = "ID")]
        template: Option<String>,
        /// Print the result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// List the project templates `prism new --template` knows.
    Templates {
        /// Print the list as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Validate the manifest, the catalog and the references between assets.
    Check {
        /// A directory or file inside the project (default: the current directory).
        path: Option<PathBuf>,
        /// Print the report as JSON.
        #[arg(long)]
        json: bool,
        /// First repair what is unambiguous: assets moved outside the Studio (their references
        /// are rewritten), missing catalog entries, entries of deleted assets.
        #[arg(long)]
        fix: bool,
        /// Warnings fail the check too.
        #[arg(long)]
        strict: bool,
    },
    /// Package the game as a macOS `.app` (S14): check, cook the referenced assets and the scripts,
    /// build in release without the Studio's link, bundle, report. Exit 1: the check found errors.
    Export {
        /// A directory or file inside the project (default: the current directory).
        path: Option<PathBuf>,
        /// The build profile (`[targets.<name>]`: `release`, `debug`, …); default `[export] target`, else `release`.
        #[arg(long)]
        target: Option<String>,
        /// Where the `.app` goes (default `dist/<target>` in the project).
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// Also write a zip of the bundle.
        #[arg(long)]
        zip: bool,
        /// Ship every asset, referenced or not.
        #[arg(long)]
        no_prune: bool,
        /// Keep the symbols in the bundled binary (default: stripped, `[export] strip`).
        #[arg(long)]
        no_strip: bool,
        /// Add one to the build number and write it back to Prism.toml (after a successful export).
        #[arg(long)]
        bump: bool,
        /// The build number to use (CI); not written back.
        #[arg(long, value_name = "N", conflicts_with = "bump")]
        build_number: Option<u32>,
        /// The version to use instead of `[export] version`.
        #[arg(long, value_name = "X.Y.Z")]
        version: Option<String>,
        /// Check and plan only: print what would ship and what would be dropped.
        #[arg(long)]
        dry_run: bool,
        /// The platform to export; only the host's is built (`--platform windows-x86_64` explains why not).
        #[arg(long, value_name = "OS-ARCH")]
        platform: Option<String>,
        /// `CARGO_TARGET_DIR` of the build.
        #[arg(long, value_name = "DIR")]
        target_dir: Option<PathBuf>,
        /// Package this binary instead of building (a build done elsewhere).
        #[arg(long, value_name = "FILE")]
        binary: Option<PathBuf>,
        /// Print the result as JSON (progress goes to stderr).
        #[arg(long)]
        json: bool,
    },
    /// Packages: asset packs, material packs, UI kits and script libraries (the local registry is
    /// `~/.prism`, or `$PRISM_HOME`).
    Pkg {
        #[command(subcommand)]
        command: pkg::PkgCommand,
    },
    /// Brings a project or package up to date with a newer Studio.
    Migrate {
        #[command(subcommand)]
        command: MigrateCommand,
    },
}

#[derive(Subcommand)]
enum MigrateCommand {
    /// Finds the `.scene.ron` files used as prefabs (role Prefab/Variant, instanced with `of:` or
    /// `base:`, or asked for by `asset::prefab`), renames them to `.prefab.ron` and rewrites every
    /// reference (scenes, data, scripts, Prism.toml, Rust sources) and the catalog.
    Prefabs {
        /// The project or package folder (default: here).
        path: Option<PathBuf>,
        /// Show what would change and write nothing.
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::New {
            dir,
            name,
            prism_path,
            gobo_path,
            template,
            json,
        } => run_new(&dir, name, prism_path, gobo_path, template, json),
        Command::Templates { json } => run_templates(json),
        Command::Check {
            path,
            json,
            fix,
            strict,
        } => run_check(path.as_deref().unwrap_or(Path::new(".")), json, fix, strict),
        Command::Export {
            path,
            target,
            out,
            zip,
            no_prune,
            no_strip,
            bump,
            build_number,
            version,
            dry_run,
            platform,
            target_dir,
            binary,
            json,
        } => export::run(export::Args {
            path: path.unwrap_or_else(|| PathBuf::from(".")),
            target,
            out,
            zip,
            no_prune,
            no_strip,
            bump,
            build_number,
            version,
            dry_run,
            platform,
            target_dir,
            binary,
            json,
        }),
        Command::Pkg { command } => pkg::run(command),
        Command::Migrate {
            command:
                MigrateCommand::Prefabs {
                    path,
                    dry_run,
                    json,
                },
        } => run_migrate_prefabs(path.as_deref().unwrap_or(Path::new(".")), dry_run, json),
    }
}

fn run_migrate_prefabs(dir: &Path, dry_run: bool, json: bool) -> ExitCode {
    match prism_studio_core::migrate::prefabs(dir, !dry_run) {
        Err(e) => fail(json, &e),
        Ok(m) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&m).unwrap_or_else(|_| "{}".into())
                );
            } else {
                let verb = if dry_run { "would rename" } else { "renamed" };
                for (old, new) in &m.renamed {
                    println!("{verb} {old} -> {new}");
                }
                for r in &m.role_fixed {
                    println!("role Level -> Prefab in {r}");
                }
                for (f, n) in &m.rewritten {
                    println!("rewrote {n} reference(s) in {f}");
                }
                for w in &m.warnings {
                    println!("warning: {w}");
                }
                if m.renamed.is_empty() && m.rewritten.is_empty() {
                    println!("nothing to migrate: no scene is used as a prefab");
                } else {
                    println!(
                        "{} prefab(s), {} file(s) rewritten, {} catalog entr{} updated{}",
                        m.renamed.len(),
                        m.rewritten.len(),
                        m.catalog_updated,
                        if m.catalog_updated == 1 { "y" } else { "ies" },
                        if dry_run { " (dry run)" } else { "" }
                    );
                }
            }
            ExitCode::SUCCESS
        }
    }
}

fn fail(json: bool, message: &str) -> ExitCode {
    if json {
        println!("{}", serde_json::json!({ "ok": false, "error": message }));
    } else {
        eprintln!("error: {message}");
    }
    ExitCode::from(2)
}

fn run_new(
    dir: &Path,
    name: Option<String>,
    prism_path: Option<PathBuf>,
    gobo_path: Option<PathBuf>,
    template: Option<String>,
    json: bool,
) -> ExitCode {
    let name = name.unwrap_or_else(|| {
        let abs = std::fs::canonicalize(dir)
            .or_else(|_| std::env::current_dir().map(|cwd| cwd.join(dir)))
            .unwrap_or_else(|_| dir.to_path_buf());
        name_from_dir(&abs)
    });
    if let Some(id) = template {
        return run_new_template(dir, &name, &id, prism_path, gobo_path, json);
    }
    let mut new = NewProject::new(&name).with_main_scene();
    if let Some(path) = gobo_path {
        match std::fs::canonicalize(&path) {
            Ok(abs) if abs.is_dir() => new.gobo_path = Some(abs),
            _ => {
                return fail(
                    json,
                    &format!("--gobo-path {}: not a directory", path.display()),
                );
            }
        }
    }
    if let Some(path) = prism_path {
        match std::fs::canonicalize(&path) {
            Ok(abs) if abs.is_dir() => new.prism_path = Some(abs),
            _ => {
                return fail(
                    json,
                    &format!("--prism-path {}: not a directory", path.display()),
                );
            }
        }
    }
    match create_project(dir, &new) {
        Ok(created) => {
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "name": name,
                        "project": created.project.root(),
                        "files": created.files,
                    })
                );
            } else {
                println!(
                    "Created project `{name}` in {}",
                    created.project.root().display()
                );
                for file in &created.files {
                    println!("  {file}");
                }
                println!("\nNext: cd {} && cargo run", dir.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(json, &e.to_string()),
    }
}

fn run_new_template(
    dir: &Path,
    name: &str,
    id: &str,
    prism_path: Option<PathBuf>,
    gobo_path: Option<PathBuf>,
    json: bool,
) -> ExitCode {
    use prism_studio_core::templates;
    let Some(template) = templates::get(id) else {
        let ids: Vec<_> = templates::all().iter().map(|t| t.id).collect();
        return fail(
            json,
            &format!("no template `{id}` (the templates are: {})", ids.join(", ")),
        );
    };
    // the flags win over the environment and the siblings
    // SAFETY: nothing else runs yet (the CLI is single-threaded here).
    unsafe {
        if let Some(p) = &prism_path {
            std::env::set_var("PRISM_STUDIO_PRISM_PATH", p);
        }
        if let Some(p) = &gobo_path {
            std::env::set_var("PRISM_STUDIO_GOBO_PATH", p);
        }
    }
    let Some(paths) = templates::Paths::detect() else {
        return fail(
            json,
            "the checkouts of bevy_prism and Gobo are not here: pass --prism-path and --gobo-path",
        );
    };
    match templates::create(dir, name, template, &paths, None) {
        Ok(project) => {
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "ok": true, "name": name, "template": id, "project": project.root() })
                );
            } else {
                println!(
                    "Created project `{name}` from the template `{id}` in {}\n\nNext: cd {} && cargo run",
                    project.root().display(),
                    dir.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(json, &e),
    }
}

fn run_templates(json: bool) -> ExitCode {
    let all = prism_studio_core::templates::all();
    if json {
        let list: Vec<_> = all
            .iter()
            .map(|t| {
                serde_json::json!({
                    "id": t.id, "name": t.name, "tagline": t.tagline, "packages": t.packages, "tags": t.tags,
                })
            })
            .collect();
        println!("{}", serde_json::json!({ "ok": true, "templates": list }));
    } else {
        for t in all {
            println!("{:<18} {}  ({})", t.id, t.name, t.tagline);
        }
    }
    ExitCode::SUCCESS
}

#[derive(Serialize)]
struct CheckOutput<'a> {
    ok: bool,
    strict: bool,
    errors: usize,
    warnings: usize,
    #[serde(flatten)]
    report: &'a CheckReport,
    /// What `--fix` did; `null` without it.
    fixed: Option<&'a FixReport>,
}

fn run_check(path: &Path, json: bool, fix: bool, strict: bool) -> ExitCode {
    let registry = KindRegistry::builtin();
    let mut fixed = None;
    if fix {
        // not a project, or a broken manifest: the check below reports it
        if let Ok(project) = Project::open(path) {
            match repair::fix_all(&project, &registry) {
                Ok(report) => fixed = Some(report),
                Err(e) => return fail(json, &format!("--fix failed: {e}")),
            }
        }
    }
    let report = check_path(path, &registry);
    let ok = report.passed(strict);
    if json {
        let out = CheckOutput {
            ok,
            strict,
            errors: report.errors(),
            warnings: report.warnings(),
            report: &report,
            fixed: fixed.as_ref(),
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&out).expect("serializable")
        );
    } else {
        if let Some(fix) = &fixed {
            print_fix(fix);
        }
        print_report(&report, strict);
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn print_fix(fix: &FixReport) {
    for m in &fix.repair.moved {
        println!("fixed: `{}` moved to `{}`", m.from, m.to);
    }
    for (file, n) in &fix.repair.rewritten {
        println!("fixed: {n} reference(s) rewritten in {file}");
    }
    for skipped in &fix.repair.skipped {
        println!("not fixed: {skipped}");
    }
    if !fix.added.is_empty() {
        println!("fixed: {} asset(s) added to the catalog", fix.added.len());
    }
    for path in &fix.dropped {
        println!("fixed: dropped the catalog entry of deleted `{path}`");
    }
    for v in &fix.ambiguous {
        println!(
            "not fixed: `{}` has several possible new homes ({}); move or edit it by hand",
            v.path,
            v.candidates
                .iter()
                .map(|c| format!("`{}`", c.path))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}

fn print_report(report: &CheckReport, strict: bool) {
    for problem in &report.problems {
        println!("{}", problem.render());
    }
    let (errors, warnings) = (report.errors(), report.warnings());
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let location = report
        .project
        .as_ref()
        .map(|p| format!(" ({})", p.display()))
        .unwrap_or_default();
    if errors == 0 && (!strict || warnings == 0) {
        let tail = if warnings > 0 {
            format!(", {}", plural(warnings, "warning"))
        } else {
            String::new()
        };
        println!(
            "prism check: ok, {}, {}{tail}{location}",
            plural(report.stats.assets, "asset"),
            plural(report.stats.references, "reference"),
        );
    } else {
        println!(
            "prism check: {}, {}{location}",
            plural(errors, "error"),
            plural(warnings, "warning"),
        );
    }
}
