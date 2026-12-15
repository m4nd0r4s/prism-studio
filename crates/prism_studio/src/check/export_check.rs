//! The scripted check of **Build & Export** (S14): a template is created, opened and exported from the
//! Export panel (pruned, zipped, build number bumped); the bundle has the plist, the release binary
//! without the Studio's link, the pruned assets, the scripts and the report; Reveal and Run name the
//! bundle; the exported binary, copied away from the project, starts and stays up with no Studio link.
//! A second export is cancelled: it stops and leaves no partial bundle behind.
//!
//! Export builds share one target folder (`target/export-check` of this repository, or
//! `PRISM_STUDIO_EXPORT_TARGET`): the first release build is minutes, later ones seconds.
//! `PRISM_STUDIO_CHECK_ONLY=export` runs it alone; `PRISM_STUDIO_EXPORT_TEMPLATE=id` picks the template.

use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use prism_studio_core::export::{ExportOutcome, Stage};

use super::export_form::{self, Measured};
use super::welcome::answer_with;
use super::*;
use crate::export_ui::{ExportCmd, Opened};
use crate::welcome::WelcomeCmd;

fn outcome(w: &World) -> Option<ExportOutcome> {
    session(w).export_state().outcome.clone()
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    let target = std::env::var_os("PRISM_STUDIO_EXPORT_TARGET")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/export-check"));
    let id = std::env::var("PRISM_STUDIO_EXPORT_TEMPLATE").unwrap_or("top-down-shooter".into());
    let dir = tmp.join("export_game");
    let copy = tmp.join("export_copy");
    let child: Arc<Mutex<Option<Child>>> = Arc::default();
    let sizes: Measured = Arc::default();

    {
        let (dir, target, id) = (dir.clone(), target.clone(), id.clone());
        p.act(2, "Create… the template", move |w, _| {
            w.resource_mut::<Studio>().target_dir = Some(target.clone());
            w.resource_mut::<Studio>().welcome.launch_docs = false;
            answer_with(w, dir.clone());
            w.write_message(StudioCommand::Welcome(WelcomeCmd::NewFromTemplate {
                id: id.clone(),
                dir: None,
            }));
        });
    }
    p.until("the template project opens", 180, |w| {
        // not the fixture project the check started from: the template's folder
        studio(w)
            .session()
            .is_some_and(|s| s.root().to_string_lossy().contains("export_game"))
            && page_ready(w, pages::ASSETS)
    });
    p.act(4, "the Export panel: profiles, nothing run yet", |w, r| {
        w.write_message(StudioCommand::Export(ExportCmd::Show));
        let s = session(w);
        let names: Vec<_> = prism_studio_core::export::profiles(s.project().manifest())
            .into_iter()
            .map(|p| p.name)
            .collect();
        r.ok(
            names.iter().any(|n| n == "release") && names.iter().any(|n| n == "debug"),
            format!("export: the profiles include release and debug ({names:?})"),
        );
        r.ok(
            !s.export_running() && !s.has_exported(),
            "export: nothing has run yet",
        );
        w.write_message(StudioCommand::Export(ExportCmd::Zip(true)));
        w.write_message(StudioCommand::Export(ExportCmd::Bump(true)));
    });
    export_form::form(p, shots, &tmp);
    export_form::small_window(p);
    {
        let target = target.clone();
        p.act(4, "Export", move |w, _| {
            w.resource_mut::<Studio>().target_dir = Some(target.clone());
            w.write_message(StudioCommand::Export(ExportCmd::Start));
        });
    }
    p.until("the export finishes", 1800, |w| outcome(w).is_some());
    {
        let (copy, child, dir, sizes) = (copy.clone(), child.clone(), dir.clone(), sizes.clone());
        p.act(6, "the bundle", move |w, r| {
            let Some(ExportOutcome::Success(out)) = outcome(w) else {
                r.ok(false, format!("export: succeeded ({:?})", outcome(w)));
                return;
            };
            r.ok(true, "export: succeeded");
            export_form::bundle(w, r, &out, &sizes);
            r.ok(
                out.app.join("Contents/Info.plist").is_file(),
                "export: Info.plist",
            );
            r.ok(
                out.binary.is_file(),
                "export: the release binary is in the bundle",
            );
            r.ok(
                out.report.studio_free,
                "export: the Studio's link is not in the binary",
            );
            r.ok(
                out.zip.as_ref().is_some_and(|z| z.is_file()),
                "export: the zip exists",
            );
            r.ok(
                out.report_json.is_file() && out.report_txt.is_file(),
                "export: the report files",
            );
            r.ok(
                out.build >= 1,
                format!("export: build number {}", out.build),
            );
            r.ok(
                out.app.join("Contents/Resources/assets").is_dir()
                    && out.app.join("Contents/Resources/scripts").is_dir(),
                "export: assets/ and scripts/ are in Resources",
            );
            r.ok(
                out.report.dropped.iter().all(|d| !d.reason.is_empty()),
                format!(
                    "export: the report says why each dropped asset is dropped ({})",
                    out.report.dropped.len()
                ),
            );
            let manifest = std::fs::read_to_string(dir.join("Prism.toml")).unwrap_or_default();
            r.ok(
                manifest.contains("build = "),
                "export: the bumped build number is in Prism.toml",
            );
            // the app, copied away from the project, with no Studio around
            let _ = std::fs::remove_dir_all(&copy);
            let ok = std::fs::create_dir_all(&copy).is_ok()
                && Command::new("cp")
                    .arg("-R")
                    .arg(&out.app)
                    .arg(&copy)
                    .status()
                    .is_ok_and(|s| s.success());
            r.ok(ok, "export: the app is copied to a temp folder");
            let exe = copy
                .join(out.app.file_name().unwrap())
                .join("Contents/MacOS")
                .join(out.binary.file_name().unwrap());
            let log = std::fs::File::create(copy.join("run.log")).unwrap();
            let c = Command::new(&exe)
                .current_dir(&copy)
                .env("GOBO_SAVE_PATH", copy.join("save"))
                .stdout(log.try_clone().unwrap())
                .stderr(log)
                .stdin(Stdio::null())
                .spawn();
            r.ok(c.is_ok(), "export: the exported binary starts");
            *child.lock().unwrap() = c.ok();
            // Reveal and Run name the zip and the app (the check never opens Finder)
            w.write_message(StudioCommand::Export(ExportCmd::Reveal));
        });
    }
    p.act(3, "Reveal in Finder / Run build name the bundle", |w, r| {
        let o = studio(w).export_ui.last_opened.clone();
        r.ok(
            matches!(&o, Some((Opened::Reveal, p)) if p.extension().is_some_and(|e| e == "zip")),
            "export: Reveal in Finder names the zip",
        );
        w.write_message(StudioCommand::Export(ExportCmd::Run));
    });
    {
        let child = child.clone();
        p.act(8, "the exported app is still up", move |w, r| {
            let o = studio(w).export_ui.last_opened.clone();
            r.ok(
                matches!(&o, Some((Opened::Run, p)) if p.extension().is_some_and(|e| e == "app")),
                "export: Run build names the app",
            );
            let mut g = child.lock().unwrap();
            let up = g.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            r.ok(up, "export: the standalone app is running after 8 s");
            if let Some(c) = g.as_mut() {
                let _ = c.kill();
                let _ = c.wait();
            }
        });
    }
    {
        let copy = copy.clone();
        p.act(2, "the standalone log is clean", move |_, r| {
            let log = std::fs::read_to_string(copy.join("run.log")).unwrap_or_default();
            r.ok(
                !log.contains("panicked") && !log.contains(" ERROR "),
                "export: no panic or error line in the standalone run",
            );
        });
    }
    // a second export is cancelled
    p.act(3, "Export again, then Cancel", |w, _| {
        w.write_message(StudioCommand::Export(ExportCmd::Prune(false)));
        w.write_message(StudioCommand::Export(ExportCmd::Start));
    });
    p.until("the export is under way", 120, |w| {
        session(w).export_running() && session(w).export_state().stage != Some(Stage::Check)
    });
    p.act(2, "Cancel", |w, _| {
        w.write_message(StudioCommand::Export(ExportCmd::Cancel));
    });
    p.until("the export stops", 120, |w| {
        !session(w).export_running() && outcome(w).is_some()
    });
    {
        let dir = dir.clone();
        p.act(2, "cancelled, nothing partial left", move |w, r| {
            r.ok(
                matches!(outcome(w), Some(ExportOutcome::Cancelled)),
                format!("export: the second export was cancelled ({:?})", outcome(w)),
            );
            let partial = std::fs::read_dir(dir.join("dist"))
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .flat_map(|t| std::fs::read_dir(t.path()).into_iter().flatten().flatten())
                .any(|e| e.file_name().to_string_lossy().contains("partial"));
            r.ok(!partial, "export: no partial bundle is left");
        });
    }
    export_form::unstripped(p, shots, &tmp, sizes.clone());
    p.act(2, "close", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
}
