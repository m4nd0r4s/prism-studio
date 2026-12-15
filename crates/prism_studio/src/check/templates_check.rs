//! The scripted check of **the project templates** (S17): each one is created through the
//! Welcome screen's Create… (the fake dialog answers the folder), opens in the Studio, passes
//! `prism check`, and Plays: the game builds, starts and the link answers; its console has no
//! error lines. Template builds share one target folder (`target/templates` of this repository, or
//! `PRISM_STUDIO_TEMPLATES_TARGET`): the first build of a game is minutes, later ones seconds.
//!
//! `PRISM_STUDIO_CHECK_ONLY=templates` runs it alone; `PRISM_STUDIO_TEMPLATES=id,id` picks some.

use prism_studio_core::check::check_path;
use prism_studio_core::kind::KindRegistry;
use prism_studio_core::play::PlayState;
use prism_studio_core::templates;

use super::welcome::answer_with;
use super::*;
use crate::welcome::WelcomeCmd;

fn running(w: &mut World) -> bool {
    matches!(
        session(w).play().state(),
        PlayState::Running { linked: true }
    )
}

fn idle(w: &mut World) -> bool {
    matches!(
        session(w).play().state(),
        PlayState::Idle | PlayState::Stopped { .. }
    )
}

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    let target = std::env::var_os("PRISM_STUDIO_TEMPLATES_TARGET")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/templates"));
    let only: Option<Vec<String>> = std::env::var("PRISM_STUDIO_TEMPLATES")
        .ok()
        .map(|v| v.split(',').map(str::to_string).collect());
    for t in templates::all() {
        if only.as_ref().is_some_and(|o| !o.iter().any(|i| i == t.id)) {
            continue;
        }
        let id = t.id;
        let dir = tmp.join(format!("tpl_{}", id.replace('-', "_")));
        {
            let (dir, target) = (dir.clone(), target.clone());
            p.act(2, &format!("{id}: Create…"), move |w, _| {
                w.resource_mut::<Studio>().target_dir = Some(target.clone());
                w.resource_mut::<Studio>().welcome.launch_docs = false;
                answer_with(w, dir.clone());
                w.write_message(StudioCommand::Welcome(WelcomeCmd::NewFromTemplate {
                    id: id.into(),
                    dir: None,
                }));
            });
        }
        p.until(&format!("{id}: the project opens"), 180, |w| {
            studio(w).is_open() && page_ready(w, pages::ASSETS)
        });
        {
            let dir = dir.clone();
            p.act(4, &format!("{id}: created and checked"), move |w, r| {
                r.ok(
                    studio(w)
                        .session()
                        .is_some_and(|s| s.root().ends_with(dir.file_name().unwrap())),
                    format!("{id}: the template's project is open"),
                );
                let report = check_path(&dir, &KindRegistry::builtin());
                r.ok(
                    report.errors() == 0 && report.warnings() == 0,
                    format!(
                        "{id}: prism check is clean ({} errors, {} warnings: {:?})",
                        report.errors(),
                        report.warnings(),
                        report
                            .problems
                            .iter()
                            .take(3)
                            .map(|p| p.message.clone())
                            .collect::<Vec<_>>()
                    ),
                );
                let main = std::fs::read_to_string(dir.join("Prism.toml")).unwrap_or_default();
                r.ok(
                    main.contains("startup_scene"),
                    format!("{id}: a startup scene is named"),
                );
                for pkg in templates::get(id).map(|t| t.packages).unwrap_or(&[]) {
                    r.ok(
                        std::fs::read_to_string(dir.join("prism.lock"))
                            .unwrap_or_default()
                            .contains(pkg),
                        format!("{id}: package {pkg} is installed"),
                    );
                }
                w.write_message(StudioCommand::TogglePlay);
            });
        }
        p.until(
            &format!("{id}: the game answers prism.hello"),
            1200,
            running,
        );
        p.act(
            600,
            &format!("{id}: the game plays for a while"),
            move |w, r| {
                let errors = session(w)
                    .play()
                    .console()
                    .iter()
                    .filter(|e| {
                        e.level >= prism_slp::Level::Error
                            && e.source != prism_studio_core::console::Source::Studio
                    })
                    .map(|e| e.message.clone())
                    .take(3)
                    .collect::<Vec<_>>();
                r.ok(
                    matches!(
                        session(w).play().state(),
                        PlayState::Running { linked: true }
                    ) && errors.is_empty(),
                    format!("{id}: running, linked, no error lines ({errors:?})"),
                );
                w.write_message(StudioCommand::TogglePlay);
            },
        );
        p.until(&format!("{id}: stopped"), 60, idle);
        p.act(2, &format!("{id}: close"), |w, _| {
            w.write_message(StudioCommand::CloseProject);
        });
        p.until(&format!("{id}: back at the hub"), 20, |w| {
            !studio(w).is_open()
        });
    }
}
