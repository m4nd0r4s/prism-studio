//! The settings form of the Export panel, driven like a hand would (part of the `export` check).
//!
//! * the sections, the rows and the sticky footer are laid out;
//! * every field is typed into: a bad bundle id or version is refused inline (an error under the
//!   field, a count in the footer, Export disabled) and nothing is written; good values are written
//!   to `[export]` of Prism.toml, and Undo (project) takes one back;
//! * the icon is chosen from outside the project (copied into `branding/`), previewed and made into an
//!   `.icns`;
//! * the Assets plan is summarised and the dropped list expands;
//! * after the exports: the builds of the output folder are listed, the stripped and the unstripped
//!   bundle sizes are compared, the output folder is chosen.

use std::sync::{Arc, Mutex};

use prism_studio_core::export::fields::{self, Field};
use prism_studio_core::export::{self, ExportOutcome, builds, human_bytes};

use super::*;
use crate::export_ui::testing as ui;
use crate::export_ui::{ExportCmd, Opened, Pick, PickBackend};
use crate::history_ui::HistoryCmd;

fn root_of(w: &World) -> PathBuf {
    session(w).root().to_path_buf()
}

fn read(w: &World, f: &Field) -> String {
    fields::read(session(w).project(), f)
}

fn toml(w: &World) -> String {
    disk(&root_of(w), "Prism.toml")
}

fn outcome(w: &World) -> Option<ExportOutcome> {
    session(w).export_state().outcome.clone()
}

/// Types `text` into a field of the form, then takes the focus away (that writes it).
fn edit(p: &mut Prog, f: Field, text: &'static str) {
    let g = f.clone();
    p.act(3, &format!("type into {}", f.id()), move |w, r| {
        r.ok(
            ui::type_into(w, &g, text),
            format!("export form: the {} field is there", g.id()),
        );
    });
    p.act(3, "leave the field", |w, _| ui::blur(w));
    p.act(5, "written", |_, _| {});
}

fn set(w: &mut World, f: Field, text: &str) {
    w.write_message(StudioCommand::Export(ExportCmd::Set(f, text.into())));
}

/// A square gradient PNG.
fn make_png(path: &Path, px: u32) {
    let img = image::RgbaImage::from_fn(px, px, |x, y| {
        image::Rgba([(x * 255 / px) as u8, (y * 255 / px) as u8, 160, 255])
    });
    img.save(path).expect("write the icon");
}

/// The panel in a window only 420 px high: its form scrolls, the last section can be reached and
/// the footer with Export stays on screen.
pub fn small_window(p: &mut Prog) {
    super::welcome::shrink(p);
    p.act(20, "the form in a short window", |w, r| {
        let (Some(last), Some(footer)) = (
            ui::entity(w, "studio.export.section.output"),
            ui::entity(w, "studio.export.footer"),
        ) else {
            r.ok(false, "export form: the last section and the footer exist");
            return;
        };
        let area = super::welcome::scroll_of(w, last).and_then(|a| {
            let n = w.get::<ComputedNode>(a)?;
            Some((
                a,
                n.size().y * n.inverse_scale_factor(),
                n.content_size().y * n.inverse_scale_factor(),
            ))
        });
        r.ok(
            area.is_some_and(|(_, h, content)| h <= 420.5 && content > h + 1.0),
            format!("export form: the form's area is shorter than its content ({area:?})"),
        );
        let f = super::welcome::bounds(w, footer);
        r.ok(
            f.is_some_and(|f| f.max.y <= 420.5 && f.min.y >= 0.0),
            format!("export form: the footer is on screen ({f:?})"),
        );
        if let Some((a, ..)) = area {
            let at = super::i3::center_of(w, a).expect("its place");
            super::i3::mouse_to(w, at);
        }
    });
    p.act(3, "export form: the wheel", |w, _| super::welcome::wheel(w));
    p.act(8, "export form: the end of the form", |w, r| {
        let Some(last) = ui::entity(w, "studio.export.section.output") else {
            r.ok(false, "export form: the last section exists");
            return;
        };
        let area = super::welcome::scroll_of(w, last);
        let at = area.and_then(|a| {
            let n = w.get::<ComputedNode>(a)?;
            let y = w.get::<ScrollPosition>(a)?.y;
            let k = n.inverse_scale_factor();
            Some((y, n.content_size().y * k, n.size().y * k))
        });
        // (scrolled, and to the very end: what is left under the view is nothing)
        r.ok(
            at.is_some_and(|(y, content, view)| y > 0.0 && content - y <= view + 1.0),
            format!("export form: the wheel reaches the end of the form ((scroll, content, view) {at:?})"),
        );
        super::welcome::restore(w);
    });
}

/// The form, before the first export: layout, validation, persistence, undo, the icon.
pub fn form(p: &mut Prog, shots: &Option<PathBuf>, tmp: &Path) {
    p.until("the panel is built", 60, |w| {
        ui::entity(w, "studio.export.footer").is_some()
    });
    p.act(6, "the form: sections, rows, the sticky footer", |w, r| {
        for sec in [
            "platform", "identity", "icon", "metadata", "build", "assets", "output"] {
            r.ok(
                ui::entity(w, &format!("studio.export.section.{sec}")).is_some(),
                format!("export form: the {sec} section"),
            );
        }
        for f in [
            Field::Title,
            Field::Identifier,
            Field::Version,
            Field::Build,
            Field::Author,
            Field::Copyright,
            Field::Description,
            Field::MinMacos,
            Field::Icon,
            Field::Out,
        ] {
            r.ok(
                ui::input(w, &f).is_some(),
                format!("export form: a {} field", f.label()),
            );
        }
        for id in ["category", "target", "strip", "zip", "prune", "auto_bump"] {
            r.ok(
                ui::entity(w, &format!("studio.export.field.{id}.row")).is_some(),
                format!("export form: the {id} row"),
            );
        }
        for id in ["start", "cancel", "reveal", "run"] {
            r.ok(
                ui::entity(w, &format!("studio.export.{id}")).is_some(),
                format!("export form: the footer has {id}"),
            );
        }
        let root = ui::rect(w, "studio.export.root");
        let foot = ui::rect(w, "studio.export.footer");
        let ident = ui::rect(w, "studio.export.section.identity");
        match (root, foot, ident) {
            (Some(root), Some(foot), Some(ident)) => r.ok(
                (foot.max.y - root.max.y).abs() < 2.0 && foot.min.y > ident.min.y,
                format!(
                    "export form: the footer is stuck to the bottom of the panel (panel {:.0}..{:.0}, footer {:.0}..{:.0})",
                    root.min.y, root.max.y, foot.min.y, foot.max.y
                ),
            ),
            _ => r.ok(
                false,
                "export form: the panel, footer and Identity section have a layout",
            ),
        }
        r.ok(
            read(w, &Field::Author).is_empty(),
            "export form: nothing is written until something is edited",
        );
    });
    p.shot(shots, "export_form_top");

    // for a phone: how it is held, and another button than Run
    p.act(4, "export for Android", |w, _| {
        set(w, Field::Platform, "android")
    });
    p.act(8, "the form for a phone", |w, r| {
        for (id, there) in [
            ("field.orientation.row", true),
            ("install", true),
            ("run", false),
        ] {
            r.ok(
                ui::entity(w, &format!("studio.export.{id}")).is_some() == there,
                format!("export form: for Android {id} is there: {there}"),
            );
        }
        r.ok(
            toml(w).contains("platform = \"android\""),
            "export form: the platform is in Prism.toml",
        );
    });
    p.shot(shots, "export_form_android");
    p.act(4, "this computer again", |w, _| set(w, Field::Platform, ""));
    p.act(6, "the form for this computer", |w, r| {
        r.ok(
            ui::entity(w, "studio.export.run").is_some() && read(w, &Field::Platform).is_empty(),
            "export form: back to this computer",
        );
    });

    // the Assets plan (with an asset nothing uses, so there is something to drop)
    p.until("the assets plan is in", 180, |w| {
        studio(w).export_ui.plan().is_some()
    });
    p.act(3, "an unused asset", |w, _| {
        let dir = root_of(w).join("assets");
        let _ = std::fs::create_dir_all(&dir);
        make_png(&dir.join("zz_unused_check.png"), 64);
        w.write_message(StudioCommand::Export(ExportCmd::Refresh));
    });
    p.until("the plan drops it", 120, |w| {
        studio(w)
            .export_ui
            .plan()
            .is_some_and(|p| p.dropped.iter().any(|d| d.path.contains("zz_unused_check")))
    });
    p.act(4, "the assets summary", |w, r| {
        let Some(pl) = studio(w).export_ui.plan().cloned() else {
            r.ok(false, "export form: the assets plan is summarised");
            return;
        };
        r.ok(
            pl.kept > 0 && ui::entity(w, "studio.export.assets.summary").is_some(),
            format!(
                "export form: assets summary: {} files ship ({}), {} dropped ({})",
                pl.kept,
                human_bytes(pl.kept_bytes),
                pl.dropped.len(),
                human_bytes(pl.dropped_bytes)
            ),
        );
        if pl.dropped.is_empty() {
            r.ok(
                ui::entity(w, "studio.export.assets.expand").is_none(),
                "export form: nothing dropped, nothing to expand",
            );
        } else {
            r.ok(
                ui::entity(w, "studio.export.assets.expand").is_some(),
                "export form: the dropped list can be expanded",
            );
            w.write_message(StudioCommand::Export(ExportCmd::ToggleDropped));
        }
    });
    p.act(6, "the dropped list is open", |w, r| {
        if studio(w).export_ui.dropped_open {
            r.ok(
                ui::entity(w, "studio.export.assets.dropped.0").is_some(),
                "export form: the dropped assets are listed with their reason",
            );
        }
    });
    p.shot(shots, "export_form_assets");
    p.act(2, "close the dropped list", |w, _| {
        if studio(w).export_ui.dropped_open {
            w.write_message(StudioCommand::Export(ExportCmd::ToggleDropped));
        }
    });

    // inline validation: a bad id is refused, shown, and not written
    edit(p, Field::Identifier, "not a bundle id!");
    p.act(4, "a bad bundle id is refused inline", |w, r| {
        r.ok(
            ui::error(w, &Field::Identifier).is_some(),
            format!(
                "export form: the bad id shows an error ({:?})",
                ui::error(w, &Field::Identifier)
            ),
        );
        r.ok(
            !toml(w).contains("not a bundle id"),
            "export form: the bad id was not written to Prism.toml",
        );
        r.ok(
            studio(w).export_ui.invalid() == 1,
            "export form: one field is refused",
        );
        r.ok(
            ui::text(w, "studio.export.invalid").is_some_and(|t| t.contains("1 field")),
            "export form: the footer says 1 field to fix",
        );
        r.ok(
            ui::disabled(w, "studio.export.start"),
            "export form: Export is disabled while a field is refused",
        );
        w.write_message(StudioCommand::Export(ExportCmd::Start));
    });
    p.act(6, "Export is refused", |w, r| {
        r.ok(
            !session(w).export_running() && !session(w).has_exported(),
            "export form: Export does nothing while a field is refused",
        );
    });
    edit(p, Field::Version, "1.x");
    p.act(4, "a bad version is refused too", |w, r| {
        r.ok(
            ui::error(w, &Field::Version).is_some() && studio(w).export_ui.invalid() == 2,
            "export form: a bad version shows an error (2 refused)",
        );
    });

    // good values are written
    edit(p, Field::Identifier, "com.prismcheck.exportgame");
    edit(p, Field::Version, "2.3.4");
    edit(p, Field::Title, "CheckGame");
    edit(p, Field::Author, "Check Studio");
    edit(p, Field::Copyright, "(c) 2026 Check Studio");
    edit(p, Field::MinMacos, "13.0");
    p.act(20, "the fields are in Prism.toml", |w, r| {
        let text = toml(w);
        r.ok(
            studio(w).export_ui.invalid() == 0 && ui::error(w, &Field::Identifier).is_none(),
            "export form: the corrected fields are no longer refused",
        );
        for (f, want) in [
            (Field::Identifier, "com.prismcheck.exportgame"),
            (Field::Version, "2.3.4"),
            (Field::Title, "CheckGame"),
            (Field::Author, "Check Studio"),
            (Field::Copyright, "(c) 2026 Check Studio"),
            (Field::MinMacos, "13.0"),
        ] {
            r.ok(
                read(w, &f) == want && text.contains(want),
                format!("export form: {} persists in Prism.toml ({want})", f.label()),
            );
        }
        r.ok(
            !ui::disabled(w, "studio.export.start"),
            "export form: Export is enabled again",
        );
        set(w, Field::Category, fields::CATEGORIES[0].0);
        set(w, Field::Description, "A game made to check the export");
    });
    p.act(4, "category and description", |w, r| {
        let text = toml(w);
        r.ok(
            read(w, &Field::Category) == fields::CATEGORIES[0].0 && text.contains("category"),
            "export form: the category persists",
        );
        r.ok(
            text.contains("A game made to check the export"),
            "export form: the description persists",
        );
        w.write_message(StudioCommand::Export(ExportCmd::BumpBuild));
        w.write_message(StudioCommand::Export(ExportCmd::Strip(false)));
    });
    p.act(4, "bump, strip off", |w, r| {
        r.ok(
            read(w, &Field::Build).parse::<u32>().is_ok_and(|b| b >= 1),
            format!(
                "export form: Bump wrote the build number ({})",
                read(w, &Field::Build)
            ),
        );
        r.ok(
            toml(w).contains("strip = false") && !studio(w).export_flag(&Field::Strip),
            "export form: strip = false is in Prism.toml",
        );
        // the reset arrow: the key goes, the default shows
        set(w, Field::Strip, "");
    });
    p.act(4, "strip back to its default", |w, r| {
        r.ok(
            !toml(w).contains("strip") && studio(w).export_flag(&Field::Strip),
            "export form: resetting strip removes the key, the default (on) shows",
        );
    });

    // undo: one step takes an edit back
    p.act(3, "an edit, then Undo (project)", |w, _| {
        set(w, Field::Author, "Undo Co");
    });
    p.until("the edit is on disk", 10, |w| toml(w).contains("Undo Co"));
    p.act(2, "Undo (project)", |w, _| {
        w.write_message(StudioCommand::History(HistoryCmd::UndoProject));
    });
    p.until("the edit is undone", 20, |w| !toml(w).contains("Undo Co"));
    p.act(4, "undone", |w, r| {
        r.ok(
            read(w, &Field::Author) == "Check Studio",
            format!(
                "export form: Undo (project) took the edit back ({})",
                read(w, &Field::Author)
            ),
        );
    });
    p.shot(shots, "export_form_identity");

    // the icon: chosen from outside the project (copied into branding/), previewed, made into an .icns
    {
        let outside = tmp.join("outside_icon.png");
        p.act(3, "choose an icon", move |w, r| {
            make_png(&outside, 1024);
            let o = outside.clone();
            w.resource_mut::<Studio>().export_ui.picker = PickBackend::new(move |_, _| {
                let o = o.clone();
                Box::pin(async move { Some(o) })
            });
            w.write_message(StudioCommand::Export(ExportCmd::Pick(Pick::Icon)));
            r.ok(true, "export form: Choose… for the icon");
        });
    }
    p.until("the icon is set", 30, |w| {
        read(w, &Field::Icon) == "branding/outside_icon.png"
    });
    p.until("the icon is previewed", 30, |w| {
        ui::entity(w, "studio.export.icon.image").is_some()
    });
    p.act(4, "the icon is in the project", |w, r| {
        r.ok(
            root_of(w).join("branding/outside_icon.png").is_file(),
            "export form: an icon from outside was copied into branding/",
        );
        r.ok(
            ui::error(w, &Field::Icon).is_none(),
            "export form: a 1024 px square PNG is accepted",
        );
        w.write_message(StudioCommand::Export(ExportCmd::GenerateIcns));
    });
    p.until("the .icns is made", 60, |w| {
        read(w, &Field::Icon).ends_with(".icns")
    });
    p.act(6, "the icns is previewed", |w, r| {
        let icon = read(w, &Field::Icon);
        r.ok(
            root_of(w).join(&icon).is_file(),
            format!("export form: Generate .icns made {icon}"),
        );
        r.ok(
            ui::entity(w, "studio.export.icon.image").is_some(),
            "export form: the .icns is previewed (a picture)",
        );
    });
    p.shot(shots, "export_form_icon");
}

/// What the stripped export measured.
#[derive(Default, Clone, Copy)]
pub struct Sizes {
    pub built: u64,
    pub binary: u64,
    pub bundle: u64,
}

pub type Measured = Arc<Mutex<Option<Sizes>>>;

/// After the first export succeeded: the plist carries the metadata, the binary is stripped, the
/// builds list shows the build. The sizes are kept for the unstripped comparison.
pub fn bundle(w: &mut World, r: &mut Report, out: &export::ExportOutput, sizes: &Measured) {
    let plist = std::fs::read_to_string(out.app.join("Contents/Info.plist")).unwrap_or_default();
    for (what, needle) in [
        ("bundle id", "com.prismcheck.exportgame"),
        ("version", "2.3.4"),
        ("minimum macOS", "13.0"),
        ("copyright", "(c) 2026 Check Studio"),
        ("description", "A game made to check the export"),
        ("category", fields::CATEGORIES[0].0),
    ] {
        r.ok(
            plist.contains(needle),
            format!("export: Info.plist has the {what} ({needle})"),
        );
    }
    r.ok(
        out.app
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("CheckGame")),
        format!(
            "export: the app is named after the title ({:?})",
            out.app.file_name()
        ),
    );
    r.ok(
        std::fs::read_dir(out.app.join("Contents/Resources"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "icns")),
        "export: the .icns is in Resources",
    );
    let rep = &out.report;
    r.ok(
        rep.stripped && rep.binary_bytes < rep.binary_bytes_built,
        format!(
            "export: the binary was stripped, {} -> {} (bundle {})",
            human_bytes(rep.binary_bytes_built),
            human_bytes(rep.binary_bytes),
            human_bytes(rep.bundle_bytes)
        ),
    );
    *sizes.lock().unwrap() = Some(Sizes {
        built: rep.binary_bytes_built,
        binary: rep.binary_bytes,
        bundle: rep.bundle_bytes,
    });
    // the builds list (the folder holds this build) and Reveal on a build
    let dir = export::default_out(session(w).project(), &studio(w).export_target());
    let list = builds::list(&dir);
    r.ok(
        list.iter()
            .any(|b| b.app_exists && b.record.build == out.build),
        format!(
            "export: the builds list has build {} ({} builds)",
            out.build,
            list.len()
        ),
    );
}

/// After the cancelled export: an export with strip off gives the size before; the builds list has
/// both; the output folder is chosen.
pub fn unstripped(p: &mut Prog, shots: &Option<PathBuf>, tmp: &Path, sizes: Measured) {
    p.act(3, "Export again, unstripped", |w, _| {
        w.write_message(StudioCommand::Export(ExportCmd::Strip(false)));
        w.write_message(StudioCommand::Export(ExportCmd::Prune(true)));
        w.write_message(StudioCommand::Export(ExportCmd::Start));
    });
    p.until("the unstripped export finishes", 900, |w| {
        matches!(outcome(w), Some(ExportOutcome::Success(_)))
    });
    p.act(4, "stripped against unstripped", move |w, r| {
        let Some(ExportOutcome::Success(out)) = outcome(w) else {
            r.ok(false, "export: the unstripped export succeeded");
            return;
        };
        let rep = &out.report;
        r.ok(!rep.stripped, "export: Strip off leaves the binary alone");
        let before = rep.bundle_bytes;
        let Some(s) = *sizes.lock().unwrap() else {
            r.ok(false, "export: the stripped sizes were measured");
            return;
        };
        r.ok(
            before > s.bundle && rep.binary_bytes >= s.built,
            format!(
                "export: bundle size, unstripped {} -> stripped {} (binary {} -> {}; saved {})",
                human_bytes(before),
                human_bytes(s.bundle),
                human_bytes(rep.binary_bytes),
                human_bytes(s.binary),
                human_bytes(before.saturating_sub(s.bundle))
            ),
        );
        let dir = export::default_out(session(w).project(), &studio(w).export_target());
        let list = builds::list(&dir);
        r.ok(
            list.len() >= 2 && list.iter().any(|b| b.record.stripped),
            format!("export: the builds list has both builds ({})", list.len()),
        );
        r.ok(
            ui::entity(w, "studio.export.build.0").is_some(),
            "export form: the Output section lists the builds",
        );
        if let Some(b) = list.first() {
            w.write_message(StudioCommand::Export(ExportCmd::RevealBuild(
                b.path.clone(),
            )));
        }
    });
    p.act(4, "Reveal on a build", |w, r| {
        r.ok(
            matches!(&studio(w).export_ui.last_opened, Some((Opened::Reveal, p)) if p.exists()),
            "export form: Reveal on a build names it",
        );
    });
    p.shot(shots, "export_form_output");
    // the output folder
    {
        let custom = tmp.join("custom_out");
        p.act(3, "choose the output folder", move |w, _| {
            let o = custom.clone();
            w.resource_mut::<Studio>().export_ui.picker = PickBackend::new(move |_, _| {
                let o = o.clone();
                Box::pin(async move { Some(o) })
            });
            w.write_message(StudioCommand::Export(ExportCmd::Pick(Pick::Out)));
        });
    }
    p.until("the folder is set", 30, |w| {
        !read(w, &Field::Out).is_empty()
    });
    p.act(4, "the output folder persists", |w, r| {
        let out = export::default_out(session(w).project(), "release");
        r.ok(
            out.ends_with("custom_out") && toml(w).contains("custom_out"),
            format!(
                "export form: the output folder persists ({})",
                out.display()
            ),
        );
        set(w, Field::Out, "");
    });
    p.act(4, "back to the default folder", |w, r| {
        r.ok(
            read(w, &Field::Out).is_empty(),
            "export form: the output folder resets to dist/<profile>",
        );
    });
}
