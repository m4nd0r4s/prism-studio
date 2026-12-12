//! The Build output panel (docs/studio-ux.md §10.2): Cargo's lines and its diagnostics in the
//! order they came, the compiler's own rendering with its colours, a diagnostic as a block you
//! can fold whose `file:line:col` opens the source, progress, Cancel, a filter, `F8` / `⇧F8`.

use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use bevy::prelude::*;
use bevy_prism::inspector::InspectorUiCommand;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::toast::{ShowToast, ToastAction};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_empty_state};
use prism_studio_core::ansi::{self, Color as Ansi, Span};
use prism_studio_core::build::{Level, LogEntry, Outcome, Stream};

use crate::commands::{Effect, StudioCommand};
use crate::model::Studio;
use crate::pages;
use crate::ui;

/// How many of Cargo's `Compiling x` lines stay in the list (the rest is one line of count).
const KEEP_STATUS_LINES: usize = 30;
/// A build that runs this long opens the panel.
const SHOW_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);
/// The list is rebuilt at most this often while a build streams.
const REBUILD_EVERY: std::time::Duration = std::time::Duration::from_millis(150);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuildFilter {
    #[default]
    All,
    Warnings,
    Errors,
}

/// What the panel remembers between builds of the list.
#[derive(Default)]
pub struct BuildUi {
    pub filter: BuildFilter,
    /// The selected diagnostic (an index of the build's diagnostics).
    pub selected: Option<usize>,
    /// Folded diagnostics.
    pub folded: HashSet<usize>,
    started: Option<Instant>,
    shown: bool,
    told: bool,
    last_bump: Option<Instant>,
    pending_bump: bool,
}

/// Something on the Build output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildCmd {
    Filter(BuildFilter),
    /// Fold or unfold a diagnostic.
    Fold(usize),
    /// Select a diagnostic and open its source.
    Select(usize),
    /// `F8`.
    Next,
    /// `⇧F8`.
    Prev,
}

/// The project-relative path of a file named by a diagnostic, if it is one of the project's
/// (`/rustc/…` and registry sources are not links).
pub fn project_rel(root: &Path, file: &str) -> Option<String> {
    let p = Path::new(file);
    let rel = if p.is_absolute() {
        p.strip_prefix(root).ok()?.to_path_buf()
    } else {
        p.to_path_buf()
    };
    let s = rel.to_string_lossy().replace('\\', "/");
    (!s.starts_with("..") && root.join(&rel).is_file()).then_some(s)
}

/// An error or a warning of the code (not rustc's tally line, nor a free-standing note such as
/// *For more information about this error, try `rustc --explain E0308`*).
fn is_problem(d: &prism_studio_core::build::Diagnostic) -> bool {
    !d.is_summary() && matches!(d.level, Level::Error | Level::Ice | Level::Warning)
}

fn passes(f: BuildFilter, l: Level) -> bool {
    match f {
        BuildFilter::All => true,
        BuildFilter::Warnings => l == Level::Warning,
        BuildFilter::Errors => matches!(l, Level::Error | Level::Ice),
    }
}

impl Studio {
    /// The ordered, filtered indexes of the build's real diagnostics.
    fn build_diags(&self) -> Vec<usize> {
        let Some(s) = self.session() else {
            return Vec::new();
        };
        s.build_state()
            .diagnostics
            .iter()
            .enumerate()
            .filter(|(_, d)| is_problem(d) && passes(self.build_ui.filter, d.level))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn run_build_out(&mut self, c: BuildCmd, fx: &mut Vec<Effect>) {
        match c {
            BuildCmd::Filter(f) => {
                self.build_ui.filter = f;
                self.revs.pages += 1;
            }
            BuildCmd::Fold(i) => {
                if !self.build_ui.folded.remove(&i) {
                    self.build_ui.folded.insert(i);
                }
                self.revs.pages += 1;
            }
            BuildCmd::Select(i) => {
                self.build_ui.selected = Some(i);
                self.revs.pages += 1;
                let Some(s) = self.session() else { return };
                let Some(d) = s.build_state().diagnostics.get(i) else {
                    return;
                };
                if let Some(span) = d.primary_span()
                    && let Some(rel) = project_rel(s.root(), &span.file)
                {
                    self.run(
                        StudioCommand::OpenDocument {
                            rel,
                            line: Some(span.line_start),
                        },
                        fx,
                    );
                }
            }
            BuildCmd::Next | BuildCmd::Prev => {
                let all = self.build_diags();
                if all.is_empty() {
                    return;
                }
                let at = self
                    .build_ui
                    .selected
                    .and_then(|s| all.iter().position(|d| *d == s));
                let next = match (c, at) {
                    (BuildCmd::Next, Some(i)) => all[(i + 1) % all.len()],
                    (BuildCmd::Next, None) => all[0],
                    (_, Some(i)) => all[(i + all.len() - 1) % all.len()],
                    (_, None) => all[all.len() - 1],
                };
                self.run_build_out(BuildCmd::Select(next), fx);
            }
        }
    }

    /// The build changed (called for every batch of its events): the list is rebuilt at most every
    /// 150 ms, the panel opens when a build passes 1.5 s or fails, and a failure is told once.
    pub fn build_changed(&mut self, fx: &mut Vec<Effect>) {
        let Some(s) = self.session() else { return };
        let running = s.build_running();
        let b = s.build_state();
        let failed = b
            .finished
            .as_ref()
            .is_some_and(|f| f.outcome == Outcome::Failed);
        let (errors, first_error) = (
            b.errors(),
            b.diagnostics
                .iter()
                .position(|d| !d.is_summary() && matches!(d.level, Level::Error | Level::Ice)),
        );
        let ui = &mut self.build_ui;
        if running {
            let started = *ui.started.get_or_insert_with(Instant::now);
            ui.told = false;
            if !ui.shown && started.elapsed() >= SHOW_AFTER {
                ui.shown = true;
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::BUILD)));
            }
        } else {
            ui.started = None;
            ui.shown = false;
            if failed && !ui.told {
                ui.told = true;
                ui.selected = first_error;
                ui.folded.clear();
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::BUILD)));
                fx.push(Effect::Toast(
                    ShowToast::error(
                        "Build failed",
                        match errors {
                            0 => "Cargo failed".to_string(),
                            1 => "1 error".to_string(),
                            n => format!("{n} errors"),
                        },
                    )
                    .action("studio.show_build", "Show"),
                ));
            }
        }
        // throttled rebuild of the list; the end of a build always rebuilds
        let due = ui.last_bump.is_none_or(|t| t.elapsed() >= REBUILD_EVERY);
        if due || !running {
            ui.last_bump = Some(Instant::now());
            ui.pending_bump = false;
            self.revs.pages += 1;
        } else {
            ui.pending_bump = true;
        }
    }

    /// A throttled rebuild that was skipped is made good once the interval has passed.
    pub fn build_tick(&mut self) -> bool {
        let ui = &mut self.build_ui;
        if ui.pending_bump && ui.last_bump.is_none_or(|t| t.elapsed() >= REBUILD_EVERY) {
            ui.pending_bump = false;
            ui.last_bump = Some(Instant::now());
            self.revs.pages += 1;
            return true;
        }
        false
    }
}

// ---- the page ---------------------------------------------------------------------------------

enum Row {
    /// `   Compiling x v0.1.0`, or a line of the game.
    Line { stderr: bool, text: String },
    /// `312 earlier crates`
    Elided(usize),
    Diag {
        idx: usize,
        level: Level,
        message: String,
        place: Option<String>,
        link: Option<(String, usize)>,
        body: Vec<Span>,
        folded: bool,
        selected: bool,
    },
}

struct View {
    open: bool,
    running: bool,
    has_built: bool,
    stale: bool,
    count: String,
    fraction: Option<f32>,
    percent: Option<String>,
    elapsed: Option<f32>,
    left: Option<f32>,
    outcome: Option<Outcome>,
    seconds: Option<f32>,
    errors: usize,
    warnings: usize,
    filter: BuildFilter,
    rows: Vec<Row>,
}

/// The rendered text without its first line (the header row says it).
fn drop_first_line(spans: Vec<Span>) -> Vec<Span> {
    let mut out = Vec::new();
    let mut dropped = false;
    for mut s in spans {
        if dropped {
            out.push(s);
        } else if let Some(i) = s.text.find('\n') {
            dropped = true;
            s.text = s.text[i + 1..].to_string();
            if !s.text.is_empty() {
                out.push(s);
            }
        }
    }
    // a trailing blank line is the compiler's spacing
    if let Some(last) = out.last_mut() {
        let t = last.text.trim_end_matches('\n').to_string();
        last.text = t;
    }
    out
}

fn view(studio: &Studio) -> View {
    let Some(s) = studio.session() else {
        return View {
            open: false,
            running: false,
            has_built: false,
            stale: false,
            count: String::new(),
            fraction: None,
            percent: None,
            elapsed: None,
            left: None,
            outcome: None,
            seconds: None,
            errors: 0,
            warnings: 0,
            filter: BuildFilter::All,
            rows: Vec::new(),
        };
    };
    let b = s.build_state();
    let ui = &studio.build_ui;
    let mut rows = Vec::new();
    let status_total = b
        .log
        .iter()
        .filter(|e| match e {
            LogEntry::Output(i) => is_status(&b.output[*i].1),
            _ => false,
        })
        .count();
    let mut skipped = status_total.saturating_sub(KEEP_STATUS_LINES);
    if skipped > 0 {
        rows.push(Row::Elided(skipped));
    }
    for e in &b.log {
        match *e {
            LogEntry::Output(i) => {
                let (stream, text) = &b.output[i];
                if is_status(text) && skipped > 0 {
                    skipped -= 1;
                    continue;
                }
                if ui.filter != BuildFilter::All {
                    continue;
                }
                rows.push(Row::Line {
                    stderr: *stream == Stream::Stderr,
                    text: text.clone(),
                });
            }
            LogEntry::Diagnostic(i) => {
                let d = &b.diagnostics[i];
                if d.is_summary() {
                    continue;
                }
                if !is_problem(d) {
                    if ui.filter == BuildFilter::All {
                        rows.push(Row::Line {
                            stderr: false,
                            text: ansi::strip(d.rendered.as_deref().unwrap_or(&d.message))
                                .trim_end()
                                .to_string(),
                        });
                    }
                    continue;
                }
                if !passes(ui.filter, d.level) {
                    continue;
                }
                let span = d.primary_span();
                let link = span
                    .and_then(|sp| project_rel(s.root(), &sp.file).map(|rel| (rel, sp.line_start)));
                rows.push(Row::Diag {
                    idx: i,
                    level: d.level,
                    message: match &d.code {
                        Some(c) => format!("{}[{c}]: {}", d.level_word(), d.message),
                        None => format!("{}: {}", d.level_word(), d.message),
                    },
                    place: span
                        .map(|sp| format!("{}:{}:{}", sp.file, sp.line_start, sp.column_start)),
                    link,
                    body: drop_first_line(ansi::parse(d.rendered.as_deref().unwrap_or(""))),
                    folded: ui.folded.contains(&i),
                    selected: ui.selected == Some(i),
                });
            }
        }
    }
    let p = &b.progress;
    View {
        open: true,
        running: b.running,
        has_built: s.has_built(),
        stale: s.build_is_stale(),
        count: p.count(),
        fraction: p.fraction(),
        percent: p.fraction().map(|f| format!("{:.0}%", f * 100.0)),
        elapsed: ui.started.map(|t| t.elapsed().as_secs_f32()),
        left: p.time_left().map(|d| d.as_secs_f32()),
        outcome: b.finished.as_ref().map(|f| f.outcome),
        seconds: b.finished.as_ref().map(|f| f.duration.as_secs_f32()),
        errors: b.errors(),
        warnings: b.warnings(),
        filter: ui.filter,
        rows,
    }
}

fn is_status(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("Compiling ") || t.starts_with("Checking ")
}

fn ansi_token(c: Option<Ansi>) -> bevy::feathers::theme::ThemeToken {
    match c {
        Some(Ansi::Red) | Some(Ansi::Magenta) => token::STATUS_ERROR,
        Some(Ansi::Yellow) => token::STATUS_WARNING,
        Some(Ansi::Green) => token::STATUS_SUCCESS,
        Some(Ansi::Blue) | Some(Ansi::Cyan) => token::ACCENT_TOOLS,
        _ => token::TEXT_SECONDARY,
    }
}

/// Styled text: one `Text`, one `TextSpan` per run.
fn spans(c: &mut Commands, theme: &PrismTheme, parent: Entity, runs: &[Span]) -> Entity {
    let font = theme.text(TextRole::MonoSmall);
    let root = c
        .spawn((
            Text::new(""),
            font.clone(),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(parent),
        ))
        .id();
    for r in runs {
        c.spawn((
            TextSpan::new(r.text.clone()),
            font.clone(),
            TextColor(theme.color(ansi_token(r.fg))),
            ChildOf(root),
        ));
    }
    root
}

pub fn build_page(world: &mut World, body: Entity) {
    let v = view(world.resource::<Studio>());
    ui::build(world, |c, theme| {
        if !v.open {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.build.empty",
                Icon::Bolt,
                "No project",
                "Open a project to build it with Cargo.",
                None,
            );
            return;
        }
        // The header: run, check, cancel, the filter, the progress.
        let bar = ui::hbox(c, body, 6.0);
        c.entity(bar).insert(Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            flex_shrink: 0.0,
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(4.0),
            ..default()
        });
        ui::button(
            c,
            theme,
            bar,
            "studio.build.run",
            "Build",
            Some(Icon::Play),
            Some(&crate::commands::kbd("B")),
            ButtonKind::Primary,
            StudioCommand::Build,
            !v.running,
        );
        ui::button(
            c,
            theme,
            bar,
            "studio.build.check",
            "Check",
            Some(Icon::Check),
            None,
            ButtonKind::Secondary,
            StudioCommand::Check,
            !v.running,
        );
        ui::button(
            c,
            theme,
            bar,
            "studio.build.cancel",
            "Cancel",
            Some(Icon::Close),
            Some(&crate::commands::kbd("Period")),
            ButtonKind::Secondary,
            StudioCommand::CancelBuild,
            v.running,
        );
        c.spawn((
            Node {
                flex_grow: 1.0,
                ..default()
            },
            ChildOf(bar),
        ));
        for (f, id, label) in [
            (BuildFilter::All, "all", "All".to_string()),
            (
                BuildFilter::Warnings,
                "warnings",
                format!("Warnings {}", v.warnings),
            ),
            (
                BuildFilter::Errors,
                "errors",
                format!("Errors {}", v.errors),
            ),
        ] {
            ui::button(
                c,
                theme,
                bar,
                format!("studio.build.filter.{id}"),
                &label,
                None,
                None,
                if v.filter == f {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
                StudioCommand::BuildOut(BuildCmd::Filter(f)),
                true,
            );
        }
        // The state line, with the bar while it runs.
        let state = ui::vbox(c, body, 3.0);
        c.entity(state).insert(Node {
            padding: UiRect::axes(Val::Px(12.0), Val::Px(2.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            flex_shrink: 0.0,
            ..default()
        });
        let (glyph, color, line) = match (v.running, v.outcome) {
            (true, _) => {
                let mut t = format!("Building {}", v.count);
                if let Some(p) = &v.percent {
                    t.push_str(&format!(" · {p}"));
                }
                if let Some(e) = v.elapsed {
                    t.push_str(&format!(" · {e:.0} s"));
                }
                if let Some(l) = v.left {
                    t.push_str(&format!(" · ~{:.0} s left", l.max(1.0)));
                }
                (Icon::Busy, token::ACCENT_TOOLS, t)
            }
            (_, Some(Outcome::Success)) => (
                Icon::Success,
                token::STATUS_SUCCESS,
                match v.warnings {
                    0 => format!("Build ok · {:.1} s", v.seconds.unwrap_or(0.0)),
                    n => format!(
                        "Build ok · {n} warning{} · {:.1} s",
                        if n == 1 { "" } else { "s" },
                        v.seconds.unwrap_or(0.0)
                    ),
                },
            ),
            (_, Some(Outcome::Failed)) => (
                Icon::Error,
                token::STATUS_ERROR,
                format!(
                    "Build failed · {} error{}, {} warning{}",
                    v.errors,
                    if v.errors == 1 { "" } else { "s" },
                    v.warnings,
                    if v.warnings == 1 { "" } else { "s" }
                ),
            ),
            (_, Some(Outcome::Cancelled)) => (
                Icon::Warning,
                token::TEXT_TERTIARY,
                "Build cancelled".to_string(),
            ),
            (_, None) => (Icon::Info, token::TEXT_TERTIARY, "No build yet".to_string()),
        };
        let head = ui::hbox(c, state, 8.0);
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
                    ui::tid("studio.build.bar"),
                    ChildOf(state),
                ))
                .id();
            c.spawn((
                Node {
                    height: Val::Percent(100.0),
                    // without a total the bar is a short pulse-less block: the count says the rest
                    width: Val::Percent(v.fraction.map_or(12.0, |f| f * 100.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::ACCENT_TOOLS)),
                ChildOf(track),
            ));
        }
        if v.stale && v.has_built && !v.running {
            ui::label(
                c,
                theme,
                state,
                TextRole::Caption,
                token::STATUS_WARNING,
                "Rust source changed since this build.",
            );
        }
        // The list.
        let scroll = ui::scroll_area(c, body);
        if v.rows.is_empty() {
            if v.has_built || v.running {
                ui::label(
                    c,
                    theme,
                    scroll,
                    TextRole::Small,
                    token::TEXT_TERTIARY,
                    if v.running {
                        "Waiting for Cargo…"
                    } else {
                        "Nothing in this filter."
                    },
                );
            } else {
                spawn_empty_state(
                    c,
                    theme,
                    scroll,
                    "studio.build.none",
                    Icon::Bolt,
                    "No build yet",
                    "Build the project with Cargo: its progress and its errors show here.",
                    None,
                );
            }
            return;
        }
        for row in &v.rows {
            match row {
                Row::Elided(n) => {
                    ui::label(
                        c,
                        theme,
                        scroll,
                        TextRole::Caption,
                        token::TEXT_TERTIARY,
                        format!("… {n} earlier crates"),
                    );
                }
                Row::Line { stderr, text } => {
                    let t = text.trim_start();
                    let (head, rest) = t.split_once(' ').unwrap_or((t, ""));
                    let green = matches!(head, "Compiling" | "Checking" | "Finished");
                    let runs = if *stderr && green {
                        vec![
                            Span {
                                text: format!("{head:>12} "),
                                fg: Some(Ansi::Green),
                                bold: true,
                            },
                            Span {
                                text: rest.to_string(),
                                fg: None,
                                bold: false,
                            },
                        ]
                    } else {
                        vec![Span {
                            text: text.clone(),
                            fg: None,
                            bold: false,
                        }]
                    };
                    spans(c, theme, scroll, &runs);
                }
                Row::Diag {
                    idx,
                    level,
                    message,
                    place,
                    link,
                    body: text,
                    folded,
                    selected,
                } => {
                    let (g, col) = match level {
                        Level::Warning => (Icon::Warning, token::STATUS_WARNING),
                        _ => (Icon::Error, token::STATUS_ERROR),
                    };
                    let block = c
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Column,
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                margin: UiRect::vertical(Val::Px(2.0)),
                                border: UiRect::left(Val::Px(3.0)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                flex_shrink: 0.0,
                                row_gap: Val::Px(2.0),
                                ..default()
                            },
                            BackgroundColor(if *selected {
                                theme.color(token::SURFACE_HIGH)
                            } else {
                                Color::NONE
                            }),
                            BorderColor::all(theme.color(col.clone())),
                            ui::tid(format!("studio.build.diag.{idx}")),
                            ChildOf(scroll),
                        ))
                        .id();
                    let head = ui::hbox(c, block, 6.0);
                    let fold = ui::clickable_row(
                        c,
                        theme,
                        head,
                        Node {
                            align_items: AlignItems::Center,
                            padding: UiRect::all(Val::Px(2.0)),
                            border_radius: BorderRadius::all(Val::Px(3.0)),
                            ..default()
                        },
                        StudioCommand::BuildOut(BuildCmd::Fold(*idx)),
                    );
                    c.entity(fold)
                        .insert(ui::tid(format!("studio.build.fold.{idx}")));
                    ui::icon(
                        c,
                        theme,
                        fold,
                        if *folded {
                            Icon::ChevronRight
                        } else {
                            Icon::ChevronDown
                        },
                        12.0,
                        token::TEXT_TERTIARY,
                    );
                    ui::icon(c, theme, head, g, 14.0, col.clone());
                    c.spawn((
                        Text::new(message.clone()),
                        theme.text(TextRole::SmallStrong),
                        TextColor(theme.color(token::TEXT_PRIMARY)),
                        Node {
                            flex_shrink: 1.0,
                            min_width: Val::Px(0.0),
                            ..default()
                        },
                        bevy_prism::inspector::widgets::kit::common::inert(),
                        ChildOf(head),
                    ));
                    if let Some(place) = place {
                        match link {
                            Some(_) => {
                                let l = ui::clickable_row(
                                    c,
                                    theme,
                                    head,
                                    Node {
                                        align_items: AlignItems::Center,
                                        padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)),
                                        border_radius: BorderRadius::all(Val::Px(3.0)),
                                        flex_shrink: 0.0,
                                        ..default()
                                    },
                                    StudioCommand::BuildOut(BuildCmd::Select(*idx)),
                                );
                                c.entity(l)
                                    .insert(ui::tid(format!("studio.build.link.{idx}")));
                                ui::label(
                                    c,
                                    theme,
                                    l,
                                    TextRole::MonoSmall,
                                    token::ACCENT_TOOLS,
                                    place.clone(),
                                );
                            }
                            None => {
                                ui::label(
                                    c,
                                    theme,
                                    head,
                                    TextRole::MonoSmall,
                                    token::TEXT_TERTIARY,
                                    place.clone(),
                                );
                            }
                        }
                    }
                    if !*folded && !text.is_empty() {
                        spans(c, theme, block, text);
                    }
                }
            }
        }
    });
}

// ---- keys, toasts -----------------------------------------------------------------------------

pub fn plugin(app: &mut App) {
    app.add_observer(on_toast_action).add_systems(Update, keys);
}

/// `F8` and `⇧F8`: the next and the previous diagnostic.
fn keys(
    input: Res<ButtonInput<KeyCode>>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    if !studio.is_open() || !input.just_pressed(KeyCode::F8) {
        return;
    }
    let shift = input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    out.write(StudioCommand::BuildOut(if shift {
        BuildCmd::Prev
    } else {
        BuildCmd::Next
    }));
}

fn on_toast_action(ev: On<ToastAction>, mut out: MessageWriter<StudioCommand>) {
    if ev.id == "studio.show_build" {
        out.write(StudioCommand::ShowBuild);
    }
}
