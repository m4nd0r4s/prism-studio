//! `prism export` (S14): the pipeline of `prism_studio_core::export` with progress on the terminal.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use prism_studio_core::Project;
use prism_studio_core::build::{BuildEvent, Level};
use prism_studio_core::export::{
    self, ExportEvent, ExportOptions, ExportOutcome, LogLevel, human_bytes,
};

pub struct Args {
    pub path: PathBuf,
    pub target: Option<String>,
    pub out: Option<PathBuf>,
    pub zip: bool,
    pub no_prune: bool,
    pub no_strip: bool,
    pub bump: bool,
    pub build_number: Option<u32>,
    pub version: Option<String>,
    pub dry_run: bool,
    pub platform: Option<String>,
    pub target_dir: Option<PathBuf>,
    pub binary: Option<PathBuf>,
    pub json: bool,
    /// Put the app on the connected phone and start it.
    pub install: bool,
}

fn install(project: &Project, apk: &Path) -> Result<String, String> {
    use prism_studio_core::export;
    let cargo = export::cargo_info(project)?;
    let id = export::settings(project, &cargo).identifier;
    export::android::install(&export::android::find_tools()?, apk, &id)
}

fn fail(json: bool, message: &str) -> ExitCode {
    if json {
        println!("{}", serde_json::json!({ "ok": false, "error": message }));
    } else {
        eprintln!("error: {message}");
    }
    ExitCode::from(2)
}

pub fn run(a: Args) -> ExitCode {
    let project = match Project::find_root(&a.path).and_then(Project::open) {
        Ok(p) => p,
        Err(e) => return fail(a.json, &e.to_string()),
    };
    let target = a
        .target
        .clone()
        .unwrap_or_else(|| export::default_target(project.manifest()));
    let mut o = ExportOptions::new(&target);
    o.out = a.out.clone().map(|p| std::path::absolute(&p).unwrap_or(p));
    let e = &project.manifest().export;
    o.zip = a.zip || e.zip.unwrap_or(false);
    o.prune = !a.no_prune && e.prune.unwrap_or(true);
    if a.no_strip {
        o.strip = Some(false);
    }
    o.dry_run = a.dry_run;
    o.platform = a.platform.clone().or_else(|| e.platform.clone());
    o.version = a.version.clone();
    o.target_dir = a.target_dir.clone();
    o.prebuilt = a.binary.clone();
    let current = project.manifest().export.build.unwrap_or(0);
    let bump = a.bump || e.auto_bump.unwrap_or(false);
    o.build = if bump {
        Some(current + 1)
    } else {
        a.build_number
    };
    // a human-readable stream on stderr (stdout is the JSON with --json)
    let say = |text: &str| {
        let _ = writeln!(std::io::stderr(), "{text}");
    };
    let handle = export::start(project.clone(), o);
    let mut state = export::ExportState::default();
    let mut last_pct = 0u32;
    for event in handle.events().iter() {
        match &event {
            ExportEvent::Stage(s) => say(&format!("== {}", s.label())),
            ExportEvent::Log(l) => say(&match l.level {
                LogLevel::Info => format!("   {}", l.text),
                // problems come rendered (`file: warning[code]: …`)
                LogLevel::Warn | LogLevel::Error => l.text.clone(),
            }),
            ExportEvent::Build(b) => match &**b {
                BuildEvent::Diagnostic(d)
                    if !d.is_summary() && matches!(d.level, Level::Error | Level::Ice) =>
                {
                    say(d.rendered.as_deref().unwrap_or(&d.message));
                }
                BuildEvent::Progress(p) => {
                    let pct = (p.fraction().unwrap_or(0.0) * 100.0) as u32 / 10 * 10;
                    if pct > last_pct {
                        last_pct = pct;
                        say(&format!("   compiling {}% ({})", pct, p.count()));
                    }
                }
                _ => {}
            },
            _ => {}
        }
        state.apply(&event);
    }
    drop(handle);
    let code = match &state.outcome {
        Some(ExportOutcome::Success(out)) => {
            if bump {
                let mut p = project.clone();
                let n = out.build as i64;
                if let Err(e) = p
                    .manifest_doc_mut()
                    .set(&["export", "build"], n)
                    .and_then(|()| p.save_manifest().map(|_| ()))
                {
                    say(&format!("warning: could not write the build number: {e}"));
                }
            }
            if a.install {
                match install(&project, &out.binary) {
                    Ok(phone) => say(&format!("   started on {phone}")),
                    Err(e) => return fail(a.json, &e),
                }
            }
            if a.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "app": out.app,
                        "zip": out.zip,
                        "binary": out.binary,
                        "version": out.version,
                        "build": out.build,
                        "report": out.report,
                        "report_file": out.report_json,
                    })
                );
            } else {
                println!("{}", out.report.render());
                println!("{}", out.app.display());
                if let Some(z) = &out.zip {
                    println!("{}", z.display());
                }
            }
            0
        }
        Some(ExportOutcome::Planned(report)) => {
            if a.json {
                println!(
                    "{}",
                    serde_json::json!({ "ok": true, "dry_run": true, "report": report })
                );
            } else {
                println!("{}", report.render());
                println!(
                    "dry run: {} would ship, {} dropped",
                    human_bytes(report.kept_bytes),
                    human_bytes(report.dropped_bytes)
                );
            }
            0
        }
        Some(ExportOutcome::Blocked) => {
            if a.json {
                println!(
                    "{}",
                    serde_json::json!({ "ok": false, "blocked": true, "problems": state.problems })
                );
            } else {
                println!("prism export: blocked, the check found errors (no build was started)");
            }
            1
        }
        Some(ExportOutcome::Failed(why)) => {
            return fail(a.json, why);
        }
        Some(ExportOutcome::Cancelled) => return fail(a.json, "cancelled"),
        None => return fail(a.json, "the export ended without a result"),
    };
    ExitCode::from(code)
}
