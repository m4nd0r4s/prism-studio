//! The Export panel (S14, docs/export.md): build profile, packaging options, the check's problems,
//! the stages with progress, the log, and, when it ends, the report with **Reveal in Finder** and
//! **Run build**. The export runs on a background thread owned by the session
//! (`Session::start_export`); this module is the commands, the panel and the toast.

use bevy::prelude::*;
use bevy_prism::inspector::InspectorUiCommand;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::toast::{ShowToast, ToastAction};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_empty_state};
use prism_studio_core::check::Severity;
use prism_studio_core::export::{self, ExportOptions, ExportOutcome, LogLevel, Stage, human_bytes};

use crate::commands::{Effect, StudioCommand, toast_err};
use crate::model::Studio;
use crate::pages;
use crate::ui;

/// What the panel remembers.
#[derive(Clone, Debug)]
pub struct ExportUi {
    /// The build profile to export (`None`: the project's default).
    pub target: Option<String>,
    pub zip: bool,
    /// Add one to the build number after a successful export.
    pub bump: bool,
    /// Drop the assets nothing references.
    pub prune: bool,
    /// The last export's result was announced.
    told: bool,
    /// The last Reveal or Run (what the scripted check reads: it never opens Finder).
    pub last_opened: Option<(Opened, std::path::PathBuf)>,
}

impl Default for ExportUi {
    fn default() -> Self {
        Self {
            target: None,
            zip: false,
            bump: false,
            prune: true,
            told: true,
            last_opened: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Reveal,
    Run,
}

/// Something on the Export panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportCmd {
    /// Show the panel.
    Show,
    /// Pick a build profile.
    Target(String),
    Zip(bool),
    Bump(bool),
    Prune(bool),
    /// Check and export.
    Start,
    /// Stop the export and remove the partial bundle.
    Cancel,
    /// Show the bundle (or the zip) in Finder.
    Reveal,
    /// Open the exported app.
    Run,
    /// Open `Prism.toml` (the profiles and `[export]` live there).
    EditManifest,
}

impl Studio {
    /// The profile the panel exports.
    pub fn export_target(&self) -> String {
        self.export_ui.target.clone().unwrap_or_else(|| {
            self.session()
                .map(|s| export::default_target(s.project().manifest()))
                .unwrap_or_else(|| "release".into())
        })
    }

    pub fn export_running(&self) -> bool {
        self.session().is_some_and(|s| s.export_running())
    }

    pub fn run_export(&mut self, c: ExportCmd, fx: &mut Vec<Effect>) {
        match c {
            ExportCmd::Show => {
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
            }
            ExportCmd::Target(t) => {
                self.export_ui.target = Some(t);
                self.revs.pages += 1;
            }
            ExportCmd::Zip(b) => {
                self.export_ui.zip = b;
                self.revs.pages += 1;
            }
            ExportCmd::Bump(b) => {
                self.export_ui.bump = b;
                self.revs.pages += 1;
            }
            ExportCmd::Prune(b) => {
                self.export_ui.prune = b;
                self.revs.pages += 1;
            }
            ExportCmd::Start => self.start_export(fx),
            ExportCmd::Cancel => {
                if let Some(s) = &self.session {
                    s.cancel_export();
                }
            }
            ExportCmd::Reveal => {
                if let Some(path) = self.export_artifact() {
                    self.export_ui.last_opened = Some((Opened::Reveal, path.clone()));
                    open_in_os(&["-R"], &path);
                }
            }
            ExportCmd::Run => {
                if let Some(path) = self
                    .session()
                    .and_then(|s| s.export_state().output().map(|o| o.app.clone()))
                {
                    self.export_ui.last_opened = Some((Opened::Run, path.clone()));
                    open_in_os(&["-n"], &path);
                }
            }
            ExportCmd::EditManifest => {
                self.run(
                    StudioCommand::OpenDocument {
                        rel: "Prism.toml".into(),
                        line: None,
                    },
                    fx,
                );
            }
        }
    }

    /// The zip if there is one (it is what you send), else the bundle.
    fn export_artifact(&self) -> Option<std::path::PathBuf> {
        let o = self.session()?.export_state().output()?;
        Some(o.zip.clone().unwrap_or_else(|| o.app.clone()))
    }

    fn start_export(&mut self, fx: &mut Vec<Effect>) {
        let target = self.export_target();
        let Some(s) = &mut self.session else { return };
        let current = s.project().manifest().export.build.unwrap_or(0);
        let mut o = ExportOptions::new(&target);
        o.zip = self.export_ui.zip;
        o.prune = self.export_ui.prune;
        if self.export_ui.bump {
            o.build = Some(current + 1);
        }
        match s.start_export(o) {
            Ok(()) => {
                self.export_ui.told = false;
                self.revs.pages += 1;
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
            }
            Err(e) => fx.push(toast_err("Cannot export", e.to_string())),
        }
    }

    /// The export produced events: the panel redraws; the end is announced once.
    pub fn export_changed(&mut self, fx: &mut Vec<Effect>) {
        self.revs.pages += 1;
        self.revs.bar += 1;
        if self.export_ui.told {
            return;
        }
        let bump = self.export_ui.bump;
        let Some(s) = &mut self.session else { return };
        let Some(outcome) = s.export_state().outcome.clone() else {
            return;
        };
        self.export_ui.told = true;
        match outcome {
            ExportOutcome::Success(out) => {
                if bump && let Err(e) = s.set_export_build(out.build) {
                    fx.push(toast_err("The build number was not written", e));
                }
                fx.push(Effect::Toast(
                    ShowToast::success(
                        "Exported",
                        format!(
                            "{} {} (build {}) · {}",
                            out.report.title,
                            out.version,
                            out.build,
                            human_bytes(out.report.bundle_bytes)
                        ),
                    )
                    .action("studio.export.reveal", "Reveal in Finder"),
                ));
            }
            ExportOutcome::Blocked => {
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
                fx.push(Effect::Toast(
                    ShowToast::error(
                        "Export blocked",
                        "The check found errors; nothing was built.",
                    )
                    .action("studio.export.show", "Show"),
                ));
            }
            ExportOutcome::Failed(why) => {
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
                fx.push(Effect::Toast(
                    ShowToast::error("Export failed", why).action("studio.export.show", "Show"),
                ));
            }
            ExportOutcome::Cancelled | ExportOutcome::Planned(_) => {}
        }
    }
}

/// `open` (macOS); on other systems the folder in the file manager.
fn open_in_os(flags: &[&str], path: &std::path::Path) {
    // the scripted check and the tests never open a window of the desktop
    if std::env::var_os("PRISM_STUDIO_CHECK").is_some() {
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .args(flags)
        .arg(path)
        .spawn();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = flags;
        let dir = if path.is_dir() {
            Some(path)
        } else {
            path.parent()
        };
        if let Some(dir) = dir {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

// ---- the panel -----------------------------------------------------------------------------------

struct View {
    open: bool,
    running: bool,
    target: String,
    profiles: Vec<(String, String, Vec<String>)>,
    zip: bool,
    bump: bool,
    prune: bool,
    summary: String,
    icon: String,
    stage: Option<Stage>,
    done: Vec<Stage>,
    fraction: f32,
    problems: Vec<(Severity, String)>,
    log: Vec<(LogLevel, String)>,
    outcome: Option<ExportOutcome>,
    started: bool,
    seconds: f32,
}

fn view(studio: &Studio) -> View {
    let Some(s) = studio.session() else {
        return View {
            open: false,
            running: false,
            target: String::new(),
            profiles: Vec::new(),
            zip: false,
            bump: false,
            prune: true,
            summary: String::new(),
            icon: String::new(),
            stage: None,
            done: Vec::new(),
            fraction: 0.0,
            problems: Vec::new(),
            log: Vec::new(),
            outcome: None,
            started: false,
            seconds: 0.0,
        };
    };
    let m = s.project().manifest();
    let settings = export::cargo_info(s.project()).ok().map(|c| {
        let mut st = export::settings(s.project(), &c);
        if studio.export_ui.bump {
            st.build += 1;
        }
        st
    });
    let state = s.export_state();
    View {
        open: true,
        running: s.export_running(),
        target: studio.export_target(),
        profiles: export::profiles(m)
            .into_iter()
            .map(|p| (p.name, p.cargo_profile, p.features))
            .collect(),
        zip: studio.export_ui.zip,
        bump: studio.export_ui.bump,
        prune: studio.export_ui.prune,
        summary: settings
            .as_ref()
            .map(|st| {
                format!(
                    "{}  {}  (build {})  ·  {}",
                    st.title, st.version, st.build, st.identifier
                )
            })
            .unwrap_or_default(),
        icon: settings
            .as_ref()
            .and_then(|st| st.icon.as_ref())
            .map(|p| {
                p.strip_prefix(s.root())
                    .unwrap_or(p)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "none".into()),
        stage: state.stage,
        done: state.done.iter().map(|(st, _)| *st).collect(),
        fraction: state.fraction(),
        problems: state
            .problems
            .iter()
            .filter(|p| p.severity != Severity::Info)
            .map(|p| (p.severity, p.render()))
            .collect(),
        log: state
            .log
            .iter()
            .rev()
            .take(40)
            .rev()
            .map(|l| (l.level, l.text.clone()))
            .collect(),
        outcome: state.outcome.clone(),
        started: s.has_exported(),
        seconds: state.started.elapsed().as_secs_f32(),
    }
}

fn caption(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: impl Into<String>) {
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        text,
    );
}

fn toggle(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: &str,
    label: &str,
    on: bool,
    cmd: ExportCmd,
) {
    ui::button(
        c,
        theme,
        parent,
        format!("studio.export.{id}"),
        label,
        Some(if on { Icon::Check } else { Icon::Minus }),
        None,
        if on {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Export(cmd),
        true,
    );
}

fn action(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    (id, label, icon, kind): (&str, &str, Icon, ButtonKind),
    cmd: ExportCmd,
    enabled: bool,
) {
    ui::button(
        c,
        theme,
        parent,
        format!("studio.export.{id}"),
        label,
        Some(icon),
        None,
        kind,
        StudioCommand::Export(cmd),
        enabled,
    );
}

pub fn build_page(world: &mut World, body: Entity) {
    let v = view(world.resource::<Studio>());
    ui::build(world, |c, theme| {
        if !v.open {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.export.empty",
                Icon::Bolt,
                "No project",
                "Open a project to package it as an app.",
                None,
            );
            return;
        }
        let scroll = ui::scroll_area(c, body);
        let col = ui::vbox(c, scroll, 8.0);
        c.entity(col).insert(Node {
            padding: UiRect::all(Val::Px(12.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            ..default()
        });
        let label = |c: &mut Commands, role, color, text: String| {
            ui::label(c, theme, col, role, color, text);
        };
        label(
            c,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            "Export for macOS".into(),
        );
        label(c, TextRole::Small, token::TEXT_SECONDARY, v.summary.clone());
        let edit = ui::hbox(c, col, 8.0);
        caption(c, theme, edit, format!("Icon: {}", v.icon));
        action(
            c,
            theme,
            edit,
            ("edit", "Edit Prism.toml", Icon::Edit, ButtonKind::Ghost),
            ExportCmd::EditManifest,
            true,
        );
        caption(
            c,
            theme,
            col,
            "Build profile ([targets.<name>] in Prism.toml: a Cargo profile and its features; `studio` never ships)",
        );
        let row = ui::hbox(c, col, 6.0);
        c.entity(row).insert(Node {
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(4.0),
            column_gap: Val::Px(6.0),
            align_items: AlignItems::Center,
            ..default()
        });
        for (name, cargo, features) in &v.profiles {
            let text = if features.is_empty() {
                format!("{name} ({cargo})")
            } else {
                format!("{name} ({cargo}, {})", features.join("+"))
            };
            ui::button(
                c,
                theme,
                row,
                format!("studio.export.target.{name}"),
                &text,
                None,
                None,
                if *name == v.target {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                },
                StudioCommand::Export(ExportCmd::Target(name.clone())),
                !v.running,
            );
        }
        let opts = ui::hbox(c, col, 6.0);
        toggle(
            c,
            theme,
            opts,
            "prune",
            "Drop unreferenced assets",
            v.prune,
            ExportCmd::Prune(!v.prune),
        );
        toggle(
            c,
            theme,
            opts,
            "zip",
            "Also a zip",
            v.zip,
            ExportCmd::Zip(!v.zip),
        );
        toggle(
            c,
            theme,
            opts,
            "bump",
            "Next build number",
            v.bump,
            ExportCmd::Bump(!v.bump),
        );
        let run = ui::hbox(c, col, 6.0);
        let success = matches!(v.outcome, Some(ExportOutcome::Success(_)));
        action(
            c,
            theme,
            run,
            ("start", "Export", Icon::Play, ButtonKind::Primary),
            ExportCmd::Start,
            !v.running,
        );
        action(
            c,
            theme,
            run,
            ("cancel", "Cancel", Icon::Close, ButtonKind::Secondary),
            ExportCmd::Cancel,
            v.running,
        );
        action(
            c,
            theme,
            run,
            (
                "reveal",
                "Reveal in Finder",
                Icon::Folder,
                ButtonKind::Secondary,
            ),
            ExportCmd::Reveal,
            success,
        );
        action(
            c,
            theme,
            run,
            ("run", "Run build", Icon::Play, ButtonKind::Secondary),
            ExportCmd::Run,
            success,
        );
        if v.started {
            let stages = ui::hbox(c, col, 10.0);
            for st in Stage::ALL {
                let (glyph, color) = if v.done.contains(&st) {
                    (Icon::Success, token::STATUS_SUCCESS)
                } else if v.stage == Some(st) && v.running {
                    (Icon::Busy, token::ACCENT_TOOLS)
                } else {
                    (Icon::Minus, token::TEXT_TERTIARY)
                };
                let one = ui::hbox(c, stages, 4.0);
                ui::icon(c, theme, one, glyph, 14.0, color);
                ui::label(
                    c,
                    theme,
                    one,
                    TextRole::Small,
                    token::TEXT_SECONDARY,
                    st.label(),
                );
            }
            let (glyph, color, line) = match &v.outcome {
                None => (
                    Icon::Busy,
                    token::ACCENT_TOOLS,
                    format!("Exporting · {:.0} s", v.seconds),
                ),
                Some(ExportOutcome::Success(o)) => (
                    Icon::Success,
                    token::STATUS_SUCCESS,
                    format!(
                        "Exported {} · {} · {} assets kept, {} dropped",
                        o.app.file_name().unwrap_or_default().to_string_lossy(),
                        human_bytes(o.report.bundle_bytes),
                        o.report.kept,
                        o.report.dropped.len()
                    ),
                ),
                Some(ExportOutcome::Blocked) => (
                    Icon::Error,
                    token::STATUS_ERROR,
                    "Blocked: fix the errors below; nothing was built".into(),
                ),
                Some(ExportOutcome::Failed(why)) => {
                    (Icon::Error, token::STATUS_ERROR, format!("Failed: {why}"))
                }
                Some(ExportOutcome::Cancelled) => (
                    Icon::Warning,
                    token::TEXT_TERTIARY,
                    "Cancelled: no partial bundle was left".into(),
                ),
                Some(ExportOutcome::Planned(_)) => {
                    (Icon::Info, token::TEXT_TERTIARY, "Planned".into())
                }
            };
            let head = ui::hbox(c, col, 8.0);
            ui::icon(c, theme, head, glyph, 16.0, color);
            ui::label(
                c,
                theme,
                head,
                TextRole::BodyStrong,
                token::TEXT_PRIMARY,
                line,
            );
            if v.running {
                let track = c
                    .spawn((
                        Node {
                            height: Val::Px(4.0),
                            width: Val::Percent(100.0),
                            max_width: Val::Px(420.0),
                            border_radius: BorderRadius::all(Val::Px(2.0)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BackgroundColor(theme.color(token::SURFACE_HIGH)),
                        ui::tid("studio.export.bar"),
                        ChildOf(col),
                    ))
                    .id();
                c.spawn((
                    Node {
                        height: Val::Percent(100.0),
                        width: Val::Percent((v.fraction * 100.0).max(2.0)),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::ACCENT_TOOLS)),
                    ChildOf(track),
                ));
            }
        }
        if !v.problems.is_empty() {
            caption(c, theme, col, "Check");
            for (i, (sev, text)) in v.problems.iter().enumerate() {
                let (glyph, color) = match sev {
                    Severity::Error => (Icon::Error, token::STATUS_ERROR),
                    _ => (Icon::Warning, token::STATUS_WARNING),
                };
                let row = ui::hbox(c, col, 6.0);
                c.entity(row)
                    .insert(ui::tid(format!("studio.export.problem.{i}")));
                ui::icon(c, theme, row, glyph, 14.0, color);
                ui::label(
                    c,
                    theme,
                    row,
                    TextRole::Small,
                    token::TEXT_PRIMARY,
                    text.clone(),
                );
            }
        }
        if let Some(ExportOutcome::Success(o)) = &v.outcome {
            caption(c, theme, col, "Report");
            for line in o.report.render().lines().take(40) {
                label(c, TextRole::Small, token::TEXT_SECONDARY, line.to_string());
            }
            caption(
                c,
                theme,
                col,
                format!("Report file: {}", o.report_txt.display()),
            );
        }
        if !v.log.is_empty() {
            caption(c, theme, col, "Log");
            for (level, text) in &v.log {
                let color = match level {
                    LogLevel::Info => token::TEXT_SECONDARY,
                    LogLevel::Warn => token::STATUS_WARNING,
                    LogLevel::Error => token::STATUS_ERROR,
                };
                label(c, TextRole::Small, color, text.clone());
            }
        }
        caption(c, theme, col, "Not yet");
        for (platform, why) in export::NOT_YET {
            label(
                c,
                TextRole::Small,
                token::TEXT_TERTIARY,
                format!("{platform}: {why}"),
            );
        }
    });
}

pub fn plugin(app: &mut App) {
    app.add_observer(on_toast_action);
}

fn on_toast_action(ev: On<ToastAction>, mut out: MessageWriter<StudioCommand>) {
    match ev.id.as_str() {
        "studio.export.reveal" => {
            out.write(StudioCommand::Export(ExportCmd::Reveal));
        }
        "studio.export.show" => {
            out.write(StudioCommand::Export(ExportCmd::Show));
        }
        _ => {}
    }
}
