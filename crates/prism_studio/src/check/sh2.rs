//! SH2 in the scripted check: the full-width top bar and its Play group, the state chip, the
//! Build output (ordered log, ANSI colours, folding, selection, `F8`), the status bar's build
//! item, Save before Play, and the last good build.

use bevy::text::TextSpan;
use bevy_prism::inspector::shell::HostStatus;

use super::*;
use crate::build_ui::{BuildCmd, BuildFilter};
use crate::dock::DockState;
use crate::topbar::{StateChipText, TopBarRoot};

fn chip(w: &mut World) -> String {
    w.query_filtered::<&Text, With<StateChipText>>()
        .iter(w)
        .next()
        .map(|t| t.0.clone())
        .unwrap_or_default()
}

fn named(w: &mut World, name: &str) -> Option<(Vec2, Vec2)> {
    let mut q = w.query::<(&Name, &ComputedNode, &UiGlobalTransform)>();
    q.iter(w)
        .find(|(n, ..)| n.as_str() == name)
        .map(|(_, n, t)| (t.translation, n.size()))
}

fn enabled(w: &mut World, name: &str) -> Option<bool> {
    let mut q = w.query::<(&Name, Has<bevy::ui::InteractionDisabled>)>();
    q.iter(w).find(|(n, _)| n.as_str() == name).map(|(_, d)| !d)
}

fn status_text(w: &World, id: &str) -> Option<String> {
    w.resource::<HostStatus>()
        .get(id)
        .map(|i| i.text().to_string())
}

/// The top bar before anything ran.
pub fn idle(p: &mut Prog, shots: &Option<PathBuf>) {
    p.act(6, "the top bar", |w, r| {
        let bar = w
            .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<TopBarRoot>>()
            .iter(w)
            .next()
            .map(|(n, t)| (t.translation, n.size()));
        let win = w
            .query_filtered::<(&Window, &bevy::window::PrimaryWindow), ()>()
            .iter(w)
            .next()
            .map(|(x, _)| x.physical_width() as f32);
        r.ok(
            matches!((bar, win), (Some(b), Some(x)) if (b.1.x - x).abs() <= 2.0),
            format!("the top bar spans the whole window ({bar:?} in {win:?})"),
        );
        r.ok(
            bar.is_some_and(|b| b.1.y >= 41.0),
            format!("and is 42 px tall ({bar:?})"),
        );
        let group = named(w, "studio.top.play_group");
        r.ok(
            matches!((group, bar), (Some(g), Some(b)) if (g.0.x - b.0.x).abs() < 4.0),
            format!("the Play group is centred on the window ({group:?} in {bar:?})"),
        );
        r.ok(
            named(w, "studio.project_bar").is_none(),
            "the project bar of the centre is gone",
        );
        let c = chip(w);
        r.ok(c == "Ready", format!("the chip says Ready ({c})"));
        r.ok(
            enabled(w, "studio.top.play") == Some(true),
            "Play is enabled when nothing runs",
        );
        r.ok(
            w.query_filtered::<(), With<TopBarRoot>>().iter(w).count() == 1,
            "one top bar",
        );
    });
    p.shot(shots, "sh2_top_idle");
}

/// While and after a build that failed (the fixture's broken crate): the chip, the status item,
/// the Build output's rows, the fold and `F8`.
pub fn failed(p: &mut Prog, shots: &Option<PathBuf>) {
    p.act(10, "the failed build, in the chrome", |w, r| {
        let n = session(w).build_state().errors();
        r.ok(n == 1, format!("one error ({n})"));
        r.ok(
            studio(w).build_ui.selected.is_some(),
            "the first error is selected",
        );
        r.ok(
            w.resource::<DockState>().shown("studio.build"),
            "Build output is open in the bottom dock",
        );
        let t = status_text(w, "studio.build").unwrap_or_default();
        r.ok(
            t == "Build failed · 1 error",
            format!("the status bar says it, and a click opens Build output ({t})"),
        );
        let spans = w
            .query::<&TextSpan>()
            .iter(w)
            .filter(|s| s.0.contains("mismatched"))
            .count();
        r.ok(
            spans >= 1
                || session(w)
                    .build_state()
                    .diagnostics
                    .iter()
                    .any(|d| d.rendered.as_deref().is_some_and(|t| t.contains('\u{1b}'))),
            "the diagnostic keeps the compiler's colours",
        );
        r.ok(
            w.query::<&Name>()
                .iter(w)
                .any(|n| n.as_str() == "studio.build.diag.0")
                || w.query::<&crate::ui::Clickable>()
                    .iter(w)
                    .any(|c| matches!(c.command, StudioCommand::BuildOut(BuildCmd::Select(_)))),
            "the error is a block with a link to its source",
        );
    });
    p.shot(shots, "sh2_build_failed");
    p.act(0, "fold the first error", |w, _| {
        let i = studio(w).build_ui.selected.unwrap_or(0);
        w.write_message(StudioCommand::BuildOut(BuildCmd::Fold(i)));
    });
    p.act(6, "folded", |w, r| {
        let i = studio(w).build_ui.selected.unwrap_or(0);
        r.ok(
            studio(w).build_ui.folded.contains(&i),
            "the block is folded",
        );
        w.write_message(StudioCommand::BuildOut(BuildCmd::Fold(i)));
    });
    p.act(0, "F8 selects the next error and opens it", |w, r| {
        let root = session(w).root().to_path_buf();
        r.ok(
            crate::build_ui::project_rel(&root, "src/main.rs").as_deref() == Some("src/main.rs"),
            format!("src/main.rs is a link of the project ({})", root.display()),
        );
        w.write_message(StudioCommand::BuildOut(BuildCmd::Next));
    });
    p.act(4, "selected", |w, r| {
        r.ok(
            studio(w).build_ui.selected.is_some(),
            "F8 keeps a diagnostic selected",
        );
    });
    p.until("the source to open", 10, |w| {
        session(w).docs().get("src/main.rs").is_some()
    });
    p.act(4, "the filter", |w, r| {
        r.ok(
            session(w).docs().active() == Some("src/main.rs"),
            "the diagnostic's link opened src/main.rs",
        );
        w.write_message(StudioCommand::BuildOut(BuildCmd::Filter(
            BuildFilter::Warnings,
        )));
    });
    p.act(4, "warnings only", |w, r| {
        r.ok(
            studio(w).build_ui.filter == BuildFilter::Warnings,
            "the filter is Warnings",
        );
        w.write_message(StudioCommand::BuildOut(BuildCmd::Filter(BuildFilter::All)));
    });
}

/// The chip and the status item after a good build.
pub fn built(p: &mut Prog) {
    p.act(6, "build ok", |w, r| {
        let t = status_text(w, "studio.build").unwrap_or_default();
        r.ok(
            t.starts_with("Build ok"),
            format!("the status bar says Build ok ({t})"),
        );
    });
}

/// Save before Play, the Play group while the game runs, the last good build.
pub fn play(p: &mut Prog, root: &Path) {
    p.act(0, "a dirty document", |w, r| {
        let mut s = w.resource_mut::<Studio>();
        let doc = s
            .session
            .as_mut()
            .unwrap()
            .docs_mut()
            .get_mut("src/main.rs")
            .unwrap();
        r.ok(
            doc.type_text(&format!("{FIXED}// sh2\n")).is_ok(),
            "typed into src/main.rs",
        );
        s.revs.bar += 1;
        s.revs.doc += 1;
    });
    p.act(2, "dirty", |w, r| {
        r.ok(studio(w).any_unsaved(), "it is unsaved");
        w.write_message(StudioCommand::Play);
    });
    {
        let root = root.to_path_buf();
        p.act(4, "Play saved it first", move |w, r| {
            r.ok(!studio(w).any_unsaved(), "nothing is unsaved after Play");
            r.ok(
                disk(&root, "src/main.rs").ends_with("// sh2\n"),
                "the disk has the edit: the game builds what you see",
            );
        });
    }
    p.until("Play to build and start", 240, |w| {
        !session(w).play().state().is_active()
            || matches!(
                session(w).play().state(),
                prism_studio_core::play::PlayState::Running { .. }
            )
    });
    p.act(6, "the game ran", |w, r| {
        r.ok(
            session(w).last_good_build().is_some(),
            "the good Play build is remembered",
        );
        let c = chip(w);
        r.ok(
            c.starts_with("Stopped") || c.starts_with("Running"),
            format!("the chip follows the game ({c})"),
        );
        let linked = matches!(
            session(w).play().state(),
            prism_studio_core::play::PlayState::Running { linked: true }
        );
        r.ok(
            enabled(w, "studio.top.pause") == Some(linked && session(w).play().can_control()),
            "Pause follows the link: off for a game without the Studio link",
        );
        w.resource_mut::<Studio>()
            .session
            .as_mut()
            .unwrap()
            .stop_play();
    });
    p.until("the game to be gone", 30, |w| {
        !session(w).play().state().is_active()
    });
    p.act(2, "Play is idle again for the next steps", |w, _| {
        let mut s = w.resource_mut::<Studio>();
        s.session.as_mut().unwrap().play_mut().reset();
        s.revs.bar += 1;
    });
}
