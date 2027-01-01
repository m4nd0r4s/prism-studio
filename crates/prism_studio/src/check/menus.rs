//! The scripted check of **the menus of Pavio** (title, pause, settings, died, subtitles) in the UI editor, on a copy of the game's own documents.
//!
//! The five `.ui.ron` of the menus and the wax kit's style sheet and prefabs (the package `prism.ui-kit-wax`, installed into the game) are copied from Pavio into the
//! fixture project; each document is opened in the editor, must be drawn (its entities have rectangles, no class is missing from the sheets) and the palette must list the kit's
//! eight widget prefabs. Without a Pavio next to the Studio the scenario is skipped.
//!
//! `PRISM_STUDIO_CHECK_ONLY=menus PRISM_STUDIO_SHOTS=<dir>` runs it alone and keeps the pictures.

use std::fs;
use std::path::Path;

use super::volley::copy_dir;
use super::*;

const DOCS: [(&str, &str); 5] = [
    ("assets/ui/title.ui.ron", "continue_t"),
    ("assets/ui/pause.ui.ron", "pause_resume_t"),
    ("assets/ui/settings.ui.ron", "settings_title"),
    ("assets/ui/died.ui.ron", "to_the_candles_t"),
    ("assets/ui/subtitles.ui.ron", "sub1"),
];

const KIT: &str = "assets/packages/prism_ui_kit_wax/ui";

fn pavio() -> Option<PathBuf> {
    let dir = std::env::var_os("PRISM_STUDIO_PAVIO")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../pavio"));
    dir.join(DOCS[0].0).is_file().then_some(dir)
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let Some(src) = pavio() else {
        p.act(1, "no Pavio next to the Studio", |_, r| {
            r.ok(true, "Pavio not found: the menus scenario is skipped")
        });
        return;
    };
    let dir = root.to_path_buf();
    p.act(2, "menus: focus the document", |w, _| focus_on(w));
    p.until("menus: the layout is focused", 10, |w| {
        w.resource::<crate::dock::DockState>().layout.focus
    });
    {
        let (src, dir) = (src.clone(), dir.clone());
        p.act(
            2,
            "menus: copy the menu documents and the wax kit",
            move |_, r| {
                let _ = fs::create_dir_all(dir.join("assets/ui"));
                for (rel, _) in DOCS {
                    let _ = fs::copy(src.join(rel), dir.join(rel));
                }
                let _ = fs::copy(
                    src.join("assets/ui/theme.style.ron"),
                    dir.join("assets/ui/theme.style.ron"),
                );
                copy_dir(&src.join(KIT), &dir.join(KIT));
                r.ok(
                    dir.join(KIT).join("wax.style.ron").is_file(),
                    "the kit's style sheet is in the project",
                );
            },
        );
    }
    super::layout2::settle(p, 60);
    for (i, (rel, seen)) in DOCS.into_iter().enumerate() {
        p.act(2, &format!("menus: open {rel}"), move |w, _| {
            w.write_message(StudioCommand::OpenDocument {
                rel: rel.into(),
                line: None,
            });
        });
        p.until(&format!("menus: {rel} is drawn"), 200, move |w| {
            let s = studio(w);
            s.ui_doc() == Some(rel)
                && s.view.mode == crate::model::ViewMode::Ui
                && w.resource::<crate::ui_editor::canvas::CanvasWorld>().builds > 0
                && s.ui.rect_of(seen).is_some()
                && s.ui.surface[0] > 100.0
        });
        p.act(
            4,
            &format!("menus: {rel} has nothing missing"),
            move |w, r| {
                let _ = seen;
                let s = studio(w);
                r.ok(
                    s.ui.problems.is_empty(),
                    format!(
                        "{rel}: the canvas had nothing it could not draw ({:?})",
                        s.ui.problems
                    ),
                );
            },
        );
        p.shot(
            shots,
            [
                "menus_title",
                "menus_pause",
                "menus_settings",
                "menus_died",
                "menus_subtitles",
            ][i],
        );
    }
    p.act(
        4,
        "menus: the palette lists the wax kit's prefabs",
        |w, r| {
            let have = |name: &str| studio(w).ui.prefabs.iter().any(|(p, _)| p.ends_with(name));
            for name in [
                "menu_item",
                "menu_row_slider",
                "menu_row_switch",
                "menu_row_choice",
                "menu_row_key",
                "menu_tab",
                "slot_tag",
                "hint_bar",
            ] {
                r.ok(
                    have(&format!("{name}.ui.ron")),
                    format!("the palette lists {name}"),
                );
            }
        },
    );
}
