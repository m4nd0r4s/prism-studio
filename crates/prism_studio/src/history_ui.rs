//! The History panel, the file history and the crash-recovery sheet (S10).
//!
//! * **History** (`studio.history`, a dockable tab, `Window ▸ History`, *Edit ▸ History*) has
//!   three tabs. **Project** is the timeline of everything that can be undone, newest first: the
//!   group's name, the files it touches, when, and a small diff summary (`+120 B −40 B · 3 edits`,
//!   `3 files`). A click is *jump to here*: everything after it is undone, or what was undone up to
//!   it is redone, one step at a time ([`prism_studio_core::session::Session::jump_to`]). A row
//!   *3 steps dropped* says where a new edit threw away what could have been redone: the History
//!   keeps **one branch** and says what it dropped. **File** is the local history of one file
//!   (`.prism/history`): its snapshots, a diff of any of them against the text now, and *Restore*
//!   (an undoable edit of the document). **Live** is the play-mode change set.
//! * `Cmd+Z` follows the focus (the focused document, or the project stack on Assets). *Edit ▸ Undo
//!   (project)* walks the project timeline whatever is focused.
//! * After a crash, opening the project offers **Restore unsaved changes** per document
//!   ([`RecoverCmd`]), with a diff of the autosave against the file.

use bevy::prelude::*;
use bevy_prism::inspector::InspectorUiCommand;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::HostPageBody;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_empty_state};
use prism_studio_core::diff::{self, Tag};
use prism_studio_core::history::{Snapshot, now_ms};
use prism_studio_core::session::{Entry, EntryKind, Stepped};

use crate::commands::{Effect, StudioCommand, toast_err, toast_ok};
use crate::model::{Prompt, Studio};
use crate::pages;
use crate::ui;

/// Rows of a diff the panel and the sheet draw at most.
const DIFF_LINES: usize = 60;

/// The panel's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// The project timeline.
    #[default]
    Project,
    /// The local history of one file.
    File,
    /// The play-mode change set.
    Live,
}

/// What the History panel and the recovery sheet keep.
#[derive(Debug, Default)]
pub struct HistoryUi {
    /// The shown tab.
    pub tab: Tab,
    /// The file the File tab shows (`None`: the active document).
    pub file: Option<String>,
    /// The snapshot of the File tab whose diff is shown.
    pub preview: Option<String>,
    /// Grows with every change of what the panel shows that the session does not know about.
    pub rev: u64,
    /// What a crash left: shown by the recovery sheet until each is restored or discarded.
    pub recover: Vec<prism_studio_core::document::Recoverable>,
    /// The recovery whose diff the sheet shows.
    pub recover_pick: Option<String>,
}

/// What the History asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum HistoryCmd {
    /// *Edit ▸ Undo (project)*.
    UndoProject,
    /// *Edit ▸ Redo (project)*.
    RedoProject,
    /// A click on a row: bring the project to just after this entry.
    Jump(u64),
    /// Another tab.
    Tab(Tab),
    /// Show the history of this file (opens the panel on the File tab).
    ShowFile(String),
    /// Show the diff of this snapshot of the shown file against its text now.
    Preview(String),
    /// Replace the shown file's text by this snapshot's (an undoable edit).
    Restore(String),
    /// The crash-recovery sheet.
    Recover(RecoverCmd),
}

/// What the crash-recovery sheet asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum RecoverCmd {
    /// Show this document's diff.
    Pick(String),
    /// Put its autosave back as unsaved edits.
    Restore(String),
    /// Throw its autosave away (it stays in the file's history).
    Discard(String),
    /// Restore every one.
    RestoreAll,
    /// Discard every one.
    DiscardAll,
    /// Decide later: the autosaves stay for the next time the project opens.
    Later,
}

impl Studio {
    /// Runs a command of the History.
    pub fn run_history(&mut self, c: HistoryCmd, fx: &mut Vec<Effect>) {
        match c {
            HistoryCmd::UndoProject => self.step_project(true, fx),
            HistoryCmd::RedoProject => self.step_project(false, fx),
            HistoryCmd::Jump(seq) => {
                let Some(s) = &mut self.session else { return };
                let (n, last) = s.jump_to(seq);
                self.after_steps(last, n, fx);
            }
            HistoryCmd::Tab(t) => {
                if self.hist.tab != t {
                    self.hist.tab = t;
                    self.hist.rev += 1;
                }
            }
            HistoryCmd::ShowFile(rel) => {
                self.hist.tab = Tab::File;
                self.hist.file = Some(rel);
                self.hist.preview = None;
                self.hist.rev += 1;
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::HISTORY)));
            }
            HistoryCmd::Preview(id) => {
                self.hist.preview = if self.hist.preview.as_deref() == Some(id.as_str()) {
                    None
                } else {
                    Some(id)
                };
                self.hist.rev += 1;
            }
            HistoryCmd::Restore(id) => self.restore_snapshot(&id, fx),
            HistoryCmd::Recover(r) => self.run_recover(r, fx),
        }
    }

    fn step_project(&mut self, undo: bool, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        let stepped = if undo {
            s.undo_project()
        } else {
            s.redo_project()
        };
        let n = usize::from(stepped.done());
        self.after_steps(stepped, n, fx);
    }

    /// Shows what an undo, a redo or a jump of the project did.
    fn after_steps(&mut self, last: Stepped, n: usize, fx: &mut Vec<Effect>) {
        if n > 0 {
            self.undone += 1;
            self.revs.bar += 1;
            self.revs.doc += 1;
            self.bump_assets();
            self.hist.rev += 1;
        }
        match last {
            Stepped::Docs { rel, .. } => {
                if let Some(s) = &mut self.session {
                    s.docs_mut().activate(&rel);
                }
                self.settle_view_mode();
            }
            Stepped::Project(_) | Stepped::Nothing => {}
            Stepped::Blocked(why) => fx.push(toast_err("Cannot go further", why)),
            Stepped::Failed(e) => fx.push(toast_err("Cannot go further", e.to_string())),
        }
        // a running game gets the undone UI document or style sheet
        if n > 0
            && let Some(rel) = self.live_doc()
        {
            self.write_through(&rel, fx);
        }
    }

    fn restore_snapshot(&mut self, id: &str, fx: &mut Vec<Effect>) {
        let Some(rel) = self.hist_file() else { return };
        let Some(s) = &mut self.session else { return };
        match s.docs_mut().restore_snapshot(&rel, id) {
            Ok(()) => {
                s.docs_mut().activate(&rel);
                self.settle_view_mode();
                self.revs.bar += 1;
                self.revs.doc += 1;
                self.hist.rev += 1;
                fx.push(toast_ok(
                    "Restored an earlier version",
                    format!("{rel} has the old text, unsaved. Cmd+Z takes it back."),
                ));
            }
            Err(e) => fx.push(toast_err("Could not restore", e.to_string())),
        }
    }

    /// The file the File tab shows: the one asked for, else the active document.
    pub fn hist_file(&self) -> Option<String> {
        self.hist.file.clone().or_else(|| {
            self.session
                .as_ref()
                .and_then(|s| s.docs().active().map(str::to_string))
        })
    }

    // ---- crash recovery ----

    /// Looks for what a crash left and, if there is any, opens the sheet. Called when a project opens.
    pub fn offer_recovery(&mut self) {
        let Some(s) = &self.session else { return };
        let found = s.docs().recoverable();
        self.hist.recover_pick = found.first().map(|r| r.rel.clone());
        self.hist.recover = found;
        if !self.hist.recover.is_empty() && !self.prompts.contains(&Prompt::Recover) {
            self.ask(Prompt::Recover);
        }
    }

    fn run_recover(&mut self, r: RecoverCmd, fx: &mut Vec<Effect>) {
        match r {
            RecoverCmd::Pick(rel) => {
                self.hist.recover_pick = Some(rel);
                self.revs.prompts += 1;
            }
            RecoverCmd::Restore(rel) => self.recover_one(&rel, true, fx),
            RecoverCmd::Discard(rel) => self.recover_one(&rel, false, fx),
            RecoverCmd::RestoreAll | RecoverCmd::DiscardAll => {
                let restore = r == RecoverCmd::RestoreAll;
                let all: Vec<String> = self.hist.recover.iter().map(|x| x.rel.clone()).collect();
                for rel in all {
                    self.recover_one(&rel, restore, fx);
                }
            }
            RecoverCmd::Later => {
                self.hist.recover.clear();
                self.close_recover_prompt();
            }
        }
    }

    fn recover_one(&mut self, rel: &str, restore: bool, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        if restore {
            if let Err(e) = s.docs_mut().restore_recovery(rel) {
                fx.push(toast_err("Could not restore", e.to_string()));
                return;
            }
            self.settle_view_mode();
        } else {
            s.docs_mut().discard_recovery(rel);
        }
        self.hist.recover.retain(|r| r.rel != rel);
        self.hist.recover_pick = self.hist.recover.first().map(|r| r.rel.clone());
        self.revs.bar += 1;
        self.revs.doc += 1;
        self.hist.rev += 1;
        if self.hist.recover.is_empty() {
            self.close_recover_prompt();
            fx.push(toast_ok(
                if restore {
                    "Unsaved changes restored"
                } else {
                    "Autosaves discarded"
                },
                if restore {
                    "They are open and unsaved, as you left them."
                } else {
                    "The text is still in each file's history."
                },
            ));
        } else {
            self.revs.prompts += 1;
        }
    }

    fn close_recover_prompt(&mut self) {
        self.prompts.retain(|p| *p != Prompt::Recover);
        self.revs.prompts += 1;
    }
}

/// Writes the autosaves of the documents with unsaved edits (about every 30 s while dirty; the
/// check shortens it with `PRISM_STUDIO_AUTOSAVE_MS`). Not a change of the model: nothing redraws.
pub fn autosave_tick(
    mut studio: ResMut<Studio>,
    mut every: Local<Option<Option<std::time::Duration>>>,
) {
    let every = *every.get_or_insert_with(|| {
        std::env::var("PRISM_STUDIO_AUTOSAVE_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .map(std::time::Duration::from_millis)
    });
    let st = studio.bypass_change_detection();
    if let Some(s) = &mut st.session {
        if let Some(e) = every {
            s.docs_mut().set_autosave_every(e);
        }
        s.docs_mut().autosave(std::time::Instant::now());
    }
}

// ---- the panel ----------------------------------------------------------------------------------

/// What a panel body was built for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistBuilt(u64);

/// A short time ago: `now`, `12 s ago`, `3 min ago`, `2 h ago`, `4 d ago`.
pub fn ago(at: u64, now: u64) -> String {
    let s = now.saturating_sub(at) / 1000;
    match s {
        0..=4 => "now".into(),
        5..=59 => format!("{s} s ago"),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86_400),
    }
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// What the panel redraws on.
fn signature(st: &Studio) -> u64 {
    let mut h = st.hist.rev;
    let mut mix = |v: u64| h = h.wrapping_mul(1_000_003).wrapping_add(v);
    mix(st.hist.tab as u64);
    if let Some(s) = st.session() {
        mix(s.undo_signature());
        mix(s.play().live_changes().len() as u64);
        mix(st.live_docs().len() as u64);
        if let Some(f) = st.hist_file() {
            mix(s.docs().get(&f).map_or(1, |d| d.revision().wrapping_add(2)));
            mix(s.docs().history().list(&f).len() as u64);
        }
    } else {
        mix(u64::MAX);
    }
    // the relative times move on
    mix(now_ms() / 15_000);
    h
}

/// The History panel's body.
pub fn build_page(world: &mut World, body: Entity) {
    let studio = world.remove_resource::<Studio>().expect("the studio");
    world.entity_mut(body).insert(HistBuilt(signature(&studio)));
    ui::build(world, |c, theme| {
        if !studio.is_open() {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.history.empty",
                Icon::History,
                "No project open",
                "Open a project: every edit, move and rename shows here, and each file keeps its saved versions.",
                None,
            );
            return;
        }
        let col = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    ..default()
                },
                ui::tid("studio.history"),
                ChildOf(body),
            ))
            .id();
        let tabs = ui::hbox(c, col, 6.0);
        for (t, id, label) in [
            (Tab::Project, "studio.history.tab.project", "Project"),
            (Tab::File, "studio.history.tab.file", "File"),
            (Tab::Live, "studio.history.tab.live", "Live edits"),
        ] {
            ui::button(
                c,
                theme,
                tabs,
                id,
                label,
                None,
                None,
                if t == studio.hist.tab {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Ghost
                },
                StudioCommand::History(HistoryCmd::Tab(t)),
                true,
            );
        }
        match studio.hist.tab {
            Tab::Project => project_tab(c, theme, col, &studio),
            Tab::File => file_tab(c, theme, col, &studio),
            Tab::Live => live_tab(c, theme, col, &studio),
        }
    });
    world.insert_resource(studio);
}

fn project_tab(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let timeline = s.timeline();
    let bar = ui::hbox(c, parent, 6.0);
    ui::button(
        c,
        theme,
        bar,
        "studio.history.undo",
        "Undo (project)",
        Some(Icon::Undo),
        None,
        ButtonKind::Secondary,
        StudioCommand::History(HistoryCmd::UndoProject),
        s.undo_project_label().is_some(),
    );
    ui::button(
        c,
        theme,
        bar,
        "studio.history.redo",
        "Redo (project)",
        Some(Icon::Redo),
        None,
        ButtonKind::Secondary,
        StudioCommand::History(HistoryCmd::RedoProject),
        s.redo_project_label().is_some(),
    );
    let steps = timeline
        .iter()
        .filter(|e| e.kind != EntryKind::Discarded)
        .count();
    let undone = timeline
        .iter()
        .filter(|e| e.kind != EntryKind::Discarded && !e.applied)
        .count();
    let line = ui::label(
        c,
        theme,
        bar,
        TextRole::Small,
        token::TEXT_SECONDARY,
        match (steps, undone) {
            (0, _) => "nothing yet".to_string(),
            (n, 0) => format!("{n} step{}", if n == 1 { "" } else { "s" }),
            (n, u) => format!("{n} steps, {u} undone"),
        },
    );
    c.entity(line).insert(ui::tid("studio.history.count"));
    let list = ui::scroll_area(c, parent);
    if timeline.is_empty() {
        ui::label(
            c,
            theme,
            list,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Edits, moves, renames and imports of this session appear here. A click goes back or forward to it.",
        );
        return;
    }
    let now = now_ms();
    for (i, e) in timeline.iter().rev().enumerate() {
        entry_row(c, theme, list, i, e, now);
    }
}

fn entry_row(c: &mut Commands, theme: &PrismTheme, list: Entity, i: usize, e: &Entry, now: u64) {
    let dim = !e.applied || e.kind == EntryKind::Discarded;
    let ink = if dim {
        token::TEXT_TERTIARY
    } else {
        token::TEXT_PRIMARY
    };
    let node = Node {
        width: Val::Percent(100.0),
        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
        column_gap: Val::Px(8.0),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    };
    let row = if e.kind == EntryKind::Discarded {
        c.spawn((node, ChildOf(list))).id()
    } else {
        ui::clickable_row(
            c,
            theme,
            list,
            node,
            StudioCommand::History(HistoryCmd::Jump(e.seq)),
        )
    };
    c.entity(row)
        .insert(ui::tid(format!("studio.history.row.{i}")));
    ui::icon(
        c,
        theme,
        row,
        match (e.kind, e.applied) {
            (EntryKind::Discarded, _) => Icon::Trash,
            (EntryKind::Project, _) => Icon::Folder,
            (_, true) => Icon::Check,
            (_, false) => Icon::Rewind,
        },
        13.0,
        if dim {
            token::TEXT_TERTIARY
        } else {
            token::ACCENT_TOOLS
        },
    );
    let text = ui::vbox(c, row, 0.0);
    c.entity(text).insert(Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    });
    ui::label(c, theme, text, TextRole::Body, ink, e.label.clone());
    let files = match e.files.as_slice() {
        [] => String::new(),
        [one] => name_of(one).to_string(),
        many => format!("{} and {} more", name_of(&many[0]), many.len() - 1),
    };
    let sub = format!("{files} \u{b7} {}", e.summary());
    ui::label(c, theme, text, TextRole::Small, token::TEXT_TERTIARY, sub);
    ui::label(
        c,
        theme,
        row,
        TextRole::Small,
        token::TEXT_TERTIARY,
        ago(e.at, now),
    );
}

fn file_tab(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let Some(rel) = studio.hist_file() else {
        ui::label(
            c,
            theme,
            parent,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Open a file, or choose Show history on an asset.",
        );
        return;
    };
    let head = ui::label(
        c,
        theme,
        parent,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        rel.clone(),
    );
    c.entity(head).insert(ui::tid("studio.history.file"));
    let snaps = s.docs().history().list(&rel);
    if snaps.is_empty() {
        ui::label(
            c,
            theme,
            parent,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "No saved versions yet. Every save keeps one here.",
        );
        return;
    }
    let current = s
        .docs()
        .get(&rel)
        .map(|d| d.text().to_string())
        .unwrap_or_default();
    let list = ui::scroll_area(c, parent);
    let now = now_ms();
    for (i, snap) in snaps.iter().enumerate() {
        snapshot_row(c, theme, list, i, snap, now, studio.hist.preview.as_deref());
        if studio.hist.preview.as_deref() == Some(snap.id.as_str())
            && let Some(old) = s.docs().history().read(&rel, &snap.id)
        {
            let d = diff::diff(&old, &current);
            ui::label(
                c,
                theme,
                list,
                TextRole::Small,
                token::TEXT_SECONDARY,
                format!("this version \u{2192} now: {}", d.summary()),
            );
            diff_block(c, theme, list, &d, "studio.history.diff");
        }
    }
}

fn snapshot_row(
    c: &mut Commands,
    theme: &PrismTheme,
    list: Entity,
    i: usize,
    snap: &Snapshot,
    now: u64,
    open: Option<&str>,
) {
    let row = ui::hbox(c, list, 8.0);
    c.entity(row).insert((
        Node {
            width: Val::Percent(100.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
            column_gap: Val::Px(8.0),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        ui::tid(format!("studio.history.snap.{i}")),
    ));
    let text = ui::vbox(c, row, 0.0);
    c.entity(text).insert(Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    });
    ui::label(
        c,
        theme,
        text,
        TextRole::Body,
        token::TEXT_PRIMARY,
        snap.kind.label(),
    );
    ui::label(
        c,
        theme,
        text,
        TextRole::Small,
        token::TEXT_TERTIARY,
        format!("{} \u{b7} {} B", ago(snap.at, now), snap.size),
    );
    let shown = open == Some(snap.id.as_str());
    ui::button(
        c,
        theme,
        row,
        format!("studio.history.snap.{i}.diff"),
        if shown { "Hide diff" } else { "Diff" },
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::History(HistoryCmd::Preview(snap.id.clone())),
        true,
    );
    ui::button(
        c,
        theme,
        row,
        format!("studio.history.snap.{i}.restore"),
        "Restore",
        Some(Icon::Undo),
        None,
        ButtonKind::Secondary,
        StudioCommand::History(HistoryCmd::Restore(snap.id.clone())),
        true,
    );
}

/// The lines of a diff, coloured, folded to what changed.
pub fn diff_block(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    d: &diff::Diff,
    id: &'static str,
) {
    let block = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(6.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            ui::tid(id),
            ChildOf(parent),
        ))
        .id();
    for l in d.hunks(2, DIFF_LINES) {
        let (mark, ink) = match l.tag {
            Tag::Add => ("+ ", token::STATUS_SUCCESS),
            Tag::Del => ("\u{2212} ", token::STATUS_ERROR),
            Tag::Same => ("  ", token::TEXT_SECONDARY),
            Tag::Gap => ("", token::TEXT_TERTIARY),
        };
        ui::label(
            c,
            theme,
            block,
            TextRole::MonoSmall,
            ink,
            format!("{mark}{}", l.text),
        );
    }
}

fn live_tab(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let items = s.play().live_changes();
    let docs = studio.live_docs();
    let any = !items.is_empty() || !docs.is_empty();
    let bar = ui::hbox(c, parent, 6.0);
    ui::button(
        c,
        theme,
        bar,
        "studio.history.live.keep",
        "Keep all",
        Some(Icon::Check),
        None,
        ButtonKind::Secondary,
        StudioCommand::Live(crate::play_ui::LiveCmd::KeepAll),
        any,
    );
    ui::button(
        c,
        theme,
        bar,
        "studio.history.live.discard",
        "Discard all",
        Some(Icon::Trash),
        None,
        ButtonKind::Ghost,
        StudioCommand::Live(crate::play_ui::LiveCmd::DiscardAll),
        any,
    );
    let list = ui::scroll_area(c, parent);
    if !any {
        ui::label(
            c,
            theme,
            list,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Edits made while the game runs (Properties, the UI editor) are collected here. Stop asks what to keep.",
        );
        return;
    }
    for (i, e) in items.iter().enumerate() {
        let who = e
            .entity_name
            .clone()
            .unwrap_or_else(|| format!("entity {}", e.entity));
        let l = ui::label(
            c,
            theme,
            list,
            TextRole::MonoSmall,
            if e.origin.is_some() {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_TERTIARY
            },
            format!(
                "{who} \u{b7} {}{}: {} \u{2192} {}",
                e.component, e.field, e.start, e.current
            ),
        );
        c.entity(l)
            .insert(ui::tid(format!("studio.history.live.{i}")));
    }
    for (j, (rel, start)) in docs.iter().enumerate() {
        let now = s.docs().get(rel).map(|d| d.text()).unwrap_or_default();
        let l = ui::label(
            c,
            theme,
            list,
            TextRole::MonoSmall,
            token::TEXT_PRIMARY,
            format!(
                "{rel} \u{b7} saved while playing  {}",
                diff::diff(start, now).summary()
            ),
        );
        c.entity(l)
            .insert(ui::tid(format!("studio.history.live.{}", items.len() + j)));
    }
}

/// Redraws the panel when what it shows moved.
pub fn sync(world: &mut World) {
    let mut q = world.query::<(Entity, &HostPageBody, Option<&HistBuilt>)>();
    let target = q
        .iter(world)
        .find(|(_, p, _)| p.0 == pages::HISTORY)
        .map(|(e, _, b)| (e, b.copied()));
    let Some((body, built)) = target else { return };
    // behind another tab it stays as it is, and catches up when it shows
    if built.is_some() && !crate::dock::dock_shows(world, pages::HISTORY) {
        return;
    }
    let sig = signature(world.resource::<Studio>());
    if built == Some(HistBuilt(sig)) {
        return;
    }
    let kids: Vec<Entity> = world
        .get::<Children>(body)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
    build_page(world, body);
}

// ---- the recovery sheet --------------------------------------------------------------------------

/// The body of the *Restore unsaved changes* sheet: one row per document with its diff summary,
/// the diff of the picked one, and per-document Restore and Discard.
pub fn recover_body(c: &mut Commands, theme: &PrismTheme, card: Entity, studio: &Studio) {
    let now = now_ms();
    let list = ui::vbox(c, card, 2.0);
    for (i, r) in studio.hist.recover.iter().enumerate() {
        let d = diff::diff(&r.disk, &r.unsaved);
        let picked = studio.hist.recover_pick.as_deref() == Some(r.rel.as_str());
        let row = ui::clickable_row(
            c,
            theme,
            list,
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                ..default()
            },
            StudioCommand::History(HistoryCmd::Recover(RecoverCmd::Pick(r.rel.clone()))),
        );
        c.entity(row)
            .insert(ui::tid(format!("studio.recover.row.{i}")));
        if picked {
            c.entity(row)
                .insert(BackgroundColor(theme.color(token::SURFACE_HIGH)));
        }
        let t = ui::label(
            c,
            theme,
            row,
            TextRole::Body,
            token::TEXT_PRIMARY,
            format!(
                "{}  \u{b7}  {}  \u{b7}  {}{}",
                name_of(&r.rel),
                d.summary(),
                ago(r.at, now),
                if r.disk_changed {
                    "  \u{b7}  the file changed since"
                } else {
                    ""
                }
            ),
        );
        c.entity(t).insert(Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            ..default()
        });
        ui::button(
            c,
            theme,
            row,
            format!("studio.recover.restore.{i}"),
            "Restore",
            Some(Icon::Undo),
            None,
            ButtonKind::Primary,
            StudioCommand::History(HistoryCmd::Recover(RecoverCmd::Restore(r.rel.clone()))),
            true,
        );
        ui::button(
            c,
            theme,
            row,
            format!("studio.recover.discard.{i}"),
            "Discard",
            None,
            None,
            ButtonKind::Ghost,
            StudioCommand::History(HistoryCmd::Recover(RecoverCmd::Discard(r.rel.clone()))),
            true,
        );
    }
    if let Some(r) = studio
        .hist
        .recover
        .iter()
        .find(|r| studio.hist.recover_pick.as_deref() == Some(r.rel.as_str()))
    {
        let d = diff::diff(&r.disk, &r.unsaved);
        diff_block(c, theme, card, &d, "studio.recover.diff");
    }
}
