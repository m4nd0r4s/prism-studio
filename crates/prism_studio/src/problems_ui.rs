//! The **Problems** panel (UX1c, B3): everything that is wrong with the project, in one list in the
//! bottom dock.
//!
//! The sources, each one read where it already lives (nothing is copied twice):
//!
//! | source | where it comes from |
//! | --- | --- |
//! | build | the last Cargo run's diagnostics (errors and warnings, `file:line`) |
//! | script | the Gobo reports of every script (errors and warnings) |
//! | scene | the open scene: a broken reference, a bad parent, a component that did not spawn |
//! | data, extension | the entries of Prism's error log the Studio pushes for them |
//! | shader, pipeline, GPU, job, asset | Prism's error log (what its Errors page listed) |
//! | graph | the open shader graph (its diagnostics and fixes) |
//!
//! A scan runs a few times a second and the panel only rebuilds when the result changed, so a fixed
//! problem leaves the list by itself. A click on a row opens the file at the line, or selects the
//! entity, and the row opens its card: the whole diagnostic and the actions Prism's Errors page
//! had (open in the external editor, the graph's fix, select the node, restore a quarantined
//! material, copy).
//!
//! The tab and the status bar show the totals. Prism's own counter in the status bar counts only
//! its error log, so it is hidden and the Studio's takes its place.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::ui::ComputedNode;
use bevy::ui_widgets::{Activate, ValueChange};
use bevy_prism::asset::{GraphDiagnostics, NodeLibrary};
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::{HostStatus, ShellAction, ShellButton, StatusItem, StatusTone};
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, ChipButton, KitClipboard, MenuChosen, MenuEntry, MenuItem, SearchChanged, Tooltip,
    spawn_button, spawn_chip_button, spawn_empty_state, spawn_search_field,
};
use bevy_prism::inspector::{InspectorUi, InspectorUiCommand, Panel};
use bevy_prism::inspector_core::graph::{Fix, PgraphIndex, problems as graph_problems};
use bevy_prism::inspector_core::problem_list::{self, Origin, RowKey};
use bevy_prism::inspector_core::{ErrorLog, GraphEditor, InspectorCommand, NodesPanelCommand};
use prism_studio_core::build::Level;
use prism_studio_core::script::Sev;

use crate::build_ui::{is_problem, project_rel};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::scene_model::SceneCmd;
use crate::{pages, ui};

/// How often the sources are read again.
const SCAN_EVERY: Duration = Duration::from_millis(200);
/// Lines of a diagnostic the card shows.
const CARD_LINES: usize = 40;

// ---- the data ---------------------------------------------------------------------------------

/// Where a problem comes from; also the order of the groups in the flat list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// The Cargo build of the project's code.
    Build,
    /// A Gobo script.
    Script,
    /// The open scene.
    Scene,
    /// A data asset.
    Data,
    /// A shader.
    Shader,
    /// A pipeline in `Err`.
    Pipeline,
    /// A wgpu error.
    Gpu,
    /// A job that failed.
    Job,
    /// The open shader graph.
    Graph,
    /// An asset that did not load.
    Asset,
    /// An editor extension.
    Extension,
}

impl Source {
    /// Every source, in order.
    pub const ALL: [Source; 11] = [
        Source::Build,
        Source::Script,
        Source::Scene,
        Source::Data,
        Source::Shader,
        Source::Pipeline,
        Source::Gpu,
        Source::Job,
        Source::Graph,
        Source::Asset,
        Source::Extension,
    ];

    /// The word the panel uses.
    pub fn label(self) -> &'static str {
        match self {
            Source::Build => "build",
            Source::Script => "script",
            Source::Scene => "scene",
            Source::Data => "data",
            Source::Shader => "shader",
            Source::Pipeline => "pipeline",
            Source::Gpu => "GPU",
            Source::Job => "job",
            Source::Graph => "graph",
            Source::Asset => "asset",
            Source::Extension => "extension",
        }
    }

    fn of_origin(o: Origin) -> Self {
        match o {
            Origin::Shader => Source::Shader,
            Origin::Pipeline => Source::Pipeline,
            Origin::Gpu => Source::Gpu,
            Origin::Job => Source::Job,
            Origin::Graph => Source::Graph,
            Origin::Asset => Source::Asset,
        }
    }
}

/// How bad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sevr {
    /// Something is broken.
    Error,
    /// Something is off.
    Warning,
}

/// One problem.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Where it comes from.
    pub source: Source,
    /// How bad.
    pub severity: Sevr,
    /// Who owns it (`script ship.gobo`, `material rock`, `entity wall`).
    pub owner: String,
    /// What is wrong, one line.
    pub message: String,
    /// The whole text.
    pub detail: String,
    /// The project file it is in (a path a document opens), when it is in one.
    pub file: Option<String>,
    /// The file as the source wrote it (Prism's editor command takes this).
    pub raw_file: Option<String>,
    /// 1-based line.
    pub line: Option<u32>,
    /// 1-based column.
    pub col: Option<u32>,
    /// How many times it was seen.
    pub count: u32,
    /// The owner is in quarantine.
    pub quarantined: bool,
    /// The scene entity it names.
    pub entity: Option<String>,
    /// The graph node it names.
    pub node: Option<String>,
    /// The graph's one-click fix.
    pub fix: Option<Fix>,
    /// The index in Prism's error log (a toast's *Open* names one).
    pub log: Option<usize>,
}

impl Item {
    /// What tells this problem from another across scans: the selection keeps it.
    pub fn ident(&self) -> String {
        format!(
            "{:?}|{}|{}|{:?}|{:?}",
            self.source, self.owner, self.message, self.file, self.line
        )
    }

    /// `file:line:col`, whatever is known.
    pub fn place(&self) -> Option<String> {
        let f = self.file.as_deref().or(self.raw_file.as_deref())?;
        Some(match (self.line, self.col) {
            (Some(l), Some(c)) => format!("{f}:{l}:{c}"),
            (Some(l), None) => format!("{f}:{l}"),
            _ => f.to_string(),
        })
    }
}

/// What the panel shows and what the user chose to see.
#[derive(Resource)]
pub struct Problems {
    /// Every problem, errors first.
    pub items: Vec<Item>,
    /// The *Errors* chip.
    pub show_errors: bool,
    /// The *Warnings* chip.
    pub show_warnings: bool,
    /// Only this source.
    pub source: Option<Source>,
    /// The text filter (every word must match).
    pub search: String,
    /// Group by file (else one flat list).
    pub by_file: bool,
    /// The row that is open.
    pub selected: Option<String>,
    /// Moves when the items change.
    pub rev: u64,
    /// Moves when anything the list shows changed (a filter, the selection, the items).
    pub view: u64,
    last_scan: Option<Instant>,
    last_error: Option<usize>,
    built: Option<u64>,
}

impl Default for Problems {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            show_errors: true,
            show_warnings: true,
            source: None,
            search: String::new(),
            by_file: true,
            selected: None,
            rev: 0,
            view: 0,
            last_scan: None,
            last_error: None,
            built: None,
        }
    }
}

impl Problems {
    /// `(errors, warnings)` over every problem, whatever the filters say.
    pub fn totals(&self) -> (usize, usize) {
        let e = self
            .items
            .iter()
            .filter(|i| i.severity == Sevr::Error)
            .count();
        (e, self.items.len() - e)
    }

    /// Whether `i` passes the filters.
    pub fn keeps(&self, i: &Item) -> bool {
        let sev = match i.severity {
            Sevr::Error => self.show_errors,
            Sevr::Warning => self.show_warnings,
        };
        if !sev || self.source.is_some_and(|s| s != i.source) {
            return false;
        }
        let hay = format!(
            "{} {} {} {}",
            i.owner,
            i.message,
            i.place().unwrap_or_default(),
            i.source.label()
        )
        .to_lowercase();
        self.search
            .to_lowercase()
            .split_whitespace()
            .all(|w| hay.contains(w))
    }

    /// The indices of the items that pass, in order.
    pub fn visible(&self) -> Vec<usize> {
        (0..self.items.len())
            .filter(|&n| self.keeps(&self.items[n]))
            .collect()
    }

    /// How many problems each source has.
    pub fn per_source(&self) -> Vec<(Source, usize)> {
        Source::ALL
            .iter()
            .map(|&s| (s, self.items.iter().filter(|i| i.source == s).count()))
            .collect()
    }

    fn touch(&mut self) {
        self.view += 1;
    }

    /// Opens the row `ident` (or closes it: `None`).
    pub fn select(&mut self, ident: Option<String>) {
        if self.selected != ident {
            self.selected = ident;
            self.touch();
        }
    }
}

/// The items grouped by file for the grouped list: `(file or "", indices)`, the problems with no
/// file last. Errors keep their place ahead of warnings inside a file.
pub fn by_file(items: &[Item], indices: &[usize]) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for &n in indices {
        let f = items[n].file.clone().unwrap_or_default();
        match groups.iter_mut().find(|(g, _)| *g == f) {
            Some((_, v)) => v.push(n),
            None => groups.push((f, vec![n])),
        }
    }
    // a file with an error comes before one with only warnings; no file comes last
    groups.sort_by_key(|(f, v)| {
        (
            f.is_empty(),
            v.iter().all(|&n| items[n].severity == Sevr::Warning),
        )
    });
    for (_, v) in &mut groups {
        v.sort_by_key(|&n| (items[n].severity, items[n].line.unwrap_or(0)));
    }
    groups
}

// ---- reading the sources ----------------------------------------------------------------------

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or_default().trim().to_string()
}

/// The path a document opens for a file a source named: a project path as it is, one relative to
/// `assets/` (Prism's asset paths) with that prefix. `None` when no such file is in the project.
pub fn doc_rel(root: &std::path::Path, file: &str) -> Option<String> {
    if let Some(r) = project_rel(root, file) {
        return Some(r);
    }
    let under = format!("assets/{}", file.trim_start_matches('/'));
    project_rel(root, &under)
}

fn scan(world: &mut World) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let studio = world.resource::<Studio>();
    let root = studio.session().map(|s| s.root().to_path_buf());
    // the build
    if let Some(s) = studio.session() {
        for d in s.build_state().diagnostics.iter().filter(|d| is_problem(d)) {
            let span = d.primary_span();
            let file = span.and_then(|sp| project_rel(s.root(), &sp.file));
            let detail = d
                .rendered
                .as_deref()
                .map(prism_studio_core::ansi::strip)
                .unwrap_or_else(|| d.message.clone());
            out.push(Item {
                source: Source::Build,
                severity: if d.level == Level::Warning {
                    Sevr::Warning
                } else {
                    Sevr::Error
                },
                owner: d.package.clone().unwrap_or_else(|| "cargo".into()),
                message: match &d.code {
                    Some(c) => format!("{}[{c}]", first_line(&d.message)),
                    None => first_line(&d.message),
                },
                detail,
                file: file.clone(),
                raw_file: span.map(|sp| sp.file.clone()),
                line: span.map(|sp| sp.line_start as u32),
                col: span.map(|sp| sp.column_start as u32),
                count: 1,
                quarantined: false,
                entity: None,
                node: None,
                fix: None,
                log: None,
            });
        }
    }
    // the scripts
    for (rel, r) in &studio.scripts.reports {
        for d in &r.diagnostics {
            // the editor's compile of a shader does not know Prism's virtual modules
            // (`package::surface`, `prism_generated::..`): those are not problems of the file
            if rel.ends_with(".wesl")
                && (d.message.contains("(virtual module)")
                    || d.message.contains("external package import"))
            {
                continue;
            }
            out.push(Item {
                // the shader reports ride with the scripts' (the editor's compile of a `.wesl`)
                source: if rel.ends_with(".wesl") {
                    Source::Shader
                } else {
                    Source::Script
                },
                severity: if d.severity == Sev::Error {
                    Sevr::Error
                } else {
                    Sevr::Warning
                },
                owner: format!(
                    "{} {}",
                    if rel.ends_with(".wesl") {
                        "shader"
                    } else {
                        "script"
                    },
                    rel.rsplit('/').next().unwrap_or(rel)
                ),
                message: first_line(&d.message),
                detail: format!("{}\n{}", d.code, d.message),
                file: Some(rel.clone()),
                raw_file: Some(rel.clone()),
                line: Some(d.line as u32),
                col: Some(d.col as u32),
                count: 1,
                quarantined: false,
                entity: None,
                node: None,
                fix: None,
                log: None,
            });
        }
    }
    // the open scene
    let st = &studio.scene;
    let scene_rel = st.current.clone();
    let scene_item = |sev: Sevr, entity: Option<String>, message: String| Item {
        source: Source::Scene,
        severity: sev,
        owner: match &entity {
            Some(e) => format!("entity {e}"),
            None => scene_rel
                .as_deref()
                .map_or("scene".into(), |r| r.rsplit('/').next().unwrap_or(r).into()),
        },
        detail: message.clone(),
        message,
        file: scene_rel.clone(),
        raw_file: scene_rel.clone(),
        line: None,
        col: None,
        count: 1,
        quarantined: false,
        entity,
        node: None,
        fix: None,
        log: None,
    };
    if st.current.is_some() {
        if let Some(e) = &st.error {
            out.push(scene_item(Sevr::Error, None, first_line(e)));
        }
        if let Some(scene) = &st.scene {
            for p in &scene.problems {
                use prism_scene::sdm::Problem as P;
                let entity = match p {
                    P::DuplicateId(e) | P::Cycle(e) => Some(e.clone()),
                    P::UnknownParent { entity, .. } => Some(entity.clone()),
                    P::BadAddress { entity, .. } | P::UnknownField { entity, .. } => entity.clone(),
                };
                out.push(scene_item(Sevr::Warning, entity, p.to_string()));
            }
        }
        for rp in &st.resolution.problems {
            use prism_scene::resolve::ProblemKind as K;
            let sev = match rp.kind {
                K::Missing { .. } | K::Cycle { .. } => Sevr::Error,
                _ => Sevr::Warning,
            };
            out.push(scene_item(sev, rp.host.clone(), rp.kind.to_string()));
        }
        for (id, msg) in &st.spawn.problems {
            out.push(scene_item(Sevr::Warning, Some(id.clone()), msg.clone()));
        }
    }
    // Prism's error log and the open graph
    let graph = {
        let editor = world.get_resource::<GraphEditor>();
        let index = world.get_resource::<PgraphIndex>();
        match (editor, index) {
            (Some(e), Some(i)) => graph_problems(
                e,
                i,
                world.get_resource::<GraphDiagnostics>(),
                world.get_resource::<NodeLibrary>(),
            ),
            _ => Vec::new(),
        }
    };
    if let Some(log) = world.get_resource::<ErrorLog>() {
        let rows = problem_list::rows_with_severity(log.entries(), log.severities(), &graph);
        for r in rows {
            let owner = r.owner.clone();
            let (source, log_ix) = match r.key {
                RowKey::Error(i) => {
                    // the scripts come from their reports, with warnings, above
                    if owner.starts_with("script ") {
                        continue;
                    }
                    let s = if owner.starts_with("data ") {
                        Source::Data
                    } else if owner.starts_with("ext:") {
                        Source::Extension
                    } else {
                        Source::of_origin(r.origin)
                    };
                    (s, Some(i))
                }
                RowKey::Graph(_) => (Source::of_origin(r.origin), None),
            };
            out.push(Item {
                source,
                severity: if r.is_error() {
                    Sevr::Error
                } else {
                    Sevr::Warning
                },
                owner,
                message: r.message,
                detail: r.detail,
                file: r
                    .file
                    .as_deref()
                    .and_then(|f| root.as_deref().and_then(|root| doc_rel(root, f))),
                raw_file: r.file,
                line: r.line,
                col: r.column,
                count: r.count,
                quarantined: r.quarantined,
                entity: None,
                node: r.node,
                fix: r.fix,
                log: log_ix,
            });
        }
    }
    out.sort_by(|a, b| {
        (
            a.severity,
            a.source,
            a.file.as_deref().unwrap_or(""),
            a.line.unwrap_or(0),
        )
            .cmp(&(
                b.severity,
                b.source,
                b.file.as_deref().unwrap_or(""),
                b.line.unwrap_or(0),
            ))
    });
    out
}

/// Reads the sources again (a few times a second) and moves [`Problems::rev`] when the list
/// changed. A toast's *Open* of an error selects it.
fn refresh(world: &mut World) {
    let now = Instant::now();
    {
        let p = world.resource::<Problems>();
        if p.last_scan
            .is_some_and(|t| now.duration_since(t) < SCAN_EVERY)
        {
            return;
        }
    }
    let items = scan(world);
    let asked = world.get_resource::<InspectorUi>().and_then(|ui| ui.error);
    let mut p = world.resource_mut::<Problems>();
    p.last_scan = Some(now);
    if p.items != items {
        p.items = items;
        p.rev += 1;
        p.touch();
        // the open row went (the problem was fixed): the card closes
        if let Some(s) = p.selected.clone()
            && !p.items.iter().any(|i| i.ident() == s)
        {
            p.selected = None;
        }
    }
    if asked != p.last_error {
        p.last_error = asked;
        if let Some(i) = asked
            && let Some(it) = p.items.iter().find(|it| it.log == Some(i))
        {
            let id = it.ident();
            p.select(Some(id));
        }
    }
}

// ---- the page ---------------------------------------------------------------------------------

/// The column the list is rebuilt into.
#[derive(Component)]
pub struct ProblemsList;

/// The panel's search field.
#[derive(Component)]
struct PSearch;

/// A filter chip of the toolbar.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum PChip {
    Errors,
    Warnings,
    ByFile,
}

/// The *Source* menu button.
#[derive(Component)]
struct PSourceButton;

/// The *Clear* button.
#[derive(Component)]
struct PClear;

/// A row of the list.
#[derive(Component)]
struct PRow(String);

/// A button of a row's card.
#[derive(Component, Clone)]
struct PAct(String, Act);

#[derive(Clone)]
enum Act {
    Open,
    External,
    Select,
    Fix,
    Node,
    Restore(String),
    Copy,
}

/// The number on the Problems tab.
#[derive(Component)]
pub struct ProblemsBadge;

/// Builds the panel into `body`: the toolbar, once, and the list's host.
pub fn build_page(world: &mut World, body: Entity) {
    let (search, errors, warnings, by_file, totals) = {
        let p = world.resource::<Problems>();
        (
            p.search.clone(),
            p.show_errors,
            p.show_warnings,
            p.by_file,
            p.totals(),
        )
    };
    let field = ui::build(world, |c, theme| {
        let bar = c
            .spawn((
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    flex_shrink: 0.0,
                    flex_wrap: FlexWrap::Wrap,
                    row_gap: Val::Px(4.0),
                    ..default()
                },
                Name::new("studio.problems.toolbar"),
                ChildOf(body),
            ))
            .id();
        let field = spawn_search_field(c, theme, bar, "studio.problems.search", "Filter problems");
        c.entity(field).insert((
            PSearch,
            Name::new("studio.problems.search"),
            Node {
                height: Val::Px(theme.metrics().field + 2.0),
                flex_grow: 1.0,
                flex_basis: Val::Px(220.0),
                min_width: Val::Px(120.0),
                max_width: Val::Px(360.0),
                align_items: AlignItems::Center,
                column_gap: Val::Px(7.0),
                padding: UiRect::axes(Val::Px(9.0), Val::Px(0.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
        ));
        for (kind, id, label, icon, on) in [
            (
                PChip::Errors,
                "studio.problems.errors",
                format!("Errors {}", totals.0),
                Icon::Error,
                errors,
            ),
            (
                PChip::Warnings,
                "studio.problems.warnings",
                format!("Warnings {}", totals.1),
                Icon::Warning,
                warnings,
            ),
        ] {
            let chip = spawn_chip_button(c, theme, bar, id, &label, Some(icon), on);
            c.entity(chip)
                .insert((kind, Name::new(id), Tooltip::new("Show or hide")));
        }
        let src = spawn_button(
            c,
            theme,
            bar,
            "studio.problems.source",
            "All sources",
            Some(Icon::Filter),
            None,
            ButtonKind::Ghost,
            Pillar::Tools,
        );
        c.entity(src).insert((
            PSourceButton,
            Name::new("studio.problems.source"),
            Tooltip::new("Source").body("Only the problems of one source."),
        ));
        let grp = spawn_chip_button(
            c,
            theme,
            bar,
            "studio.problems.by_file",
            "By file",
            Some(Icon::File),
            by_file,
        );
        c.entity(grp).insert((
            PChip::ByFile,
            Name::new("studio.problems.by_file"),
            Tooltip::new("Group by file").body("One header per file, or one flat list."),
        ));
        let clear = spawn_button(
            c,
            theme,
            bar,
            "studio.problems.clear",
            "Clear",
            Some(Icon::Trash),
            None,
            ButtonKind::Ghost,
            Pillar::Tools,
        );
        c.entity(clear).insert((
            PClear,
            Name::new("studio.problems.clear"),
            Tooltip::new("Clear the log").body(
                "Empties Prism's error log (shader, pipeline, GPU, job, asset, data). Build, script and scene problems go when they are fixed.",
            ),
        ));
        c.spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ProblemsList,
            Name::new("studio.problems.list"),
            ChildOf(body),
        ));
        field
    });
    if !search.is_empty()
        && let Some(input) = world
            .get::<bevy_prism::inspector::widgets::kit::SearchField>(field)
            .map(|s| s.input)
        && let Some(mut e) = world.get_mut::<bevy::text::EditableText>(input)
    {
        e.editor_mut().set_text(&search);
    }
    world.resource_mut::<Problems>().built = None;
}

/// Rebuilds the list when something it shows changed, and writes the counts on the chips.
fn sync_list(world: &mut World) {
    let host = world
        .query_filtered::<(Entity, &ComputedNode), With<ProblemsList>>()
        .iter(world)
        .next()
        .map(|(e, n)| (e, n.size().x > 0.0));
    let Some((host, shown)) = host else { return };
    // the chips' counts
    let (errors, warnings) = world.resource::<Problems>().totals();
    let labels: Vec<(Entity, String)> = world
        .query::<(&PChip, &ChipButton)>()
        .iter(world)
        .filter_map(|(k, c)| match k {
            PChip::Errors => Some((c.label, format!("Errors {errors}"))),
            PChip::Warnings => Some((c.label, format!("Warnings {warnings}"))),
            PChip::ByFile => None,
        })
        .collect();
    for (e, s) in labels {
        if let Some(mut t) = world.get_mut::<Text>(e)
            && t.0 != s
        {
            t.0 = s;
        }
    }
    if !shown {
        return;
    }
    let view = world.resource::<Problems>().view;
    if world.resource::<Problems>().built == Some(view) {
        return;
    }
    world.resource_mut::<Problems>().built = Some(view);
    let kids: Vec<Entity> = world
        .get::<Children>(host)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
    let (items, visible, selected, by_file_on, open, source) = {
        let p = world.resource::<Problems>();
        (
            p.items.clone(),
            p.visible(),
            p.selected.clone(),
            p.by_file,
            world.resource::<Studio>().is_open(),
            p.source,
        )
    };
    let source_label = source.map_or("All sources".to_string(), |s| s.label().to_string());
    // the Source button says what it filters
    let button = world
        .query_filtered::<Entity, With<PSourceButton>>()
        .iter(world)
        .next();
    if let Some(b) = button {
        set_button_text(world, b, &source_label);
    }
    ui::build(world, |c, theme| {
        if !open {
            spawn_empty_state(
                c,
                theme,
                host,
                "studio.problems.empty",
                Icon::Warning,
                "No project",
                "Open a project to see its problems.",
                None,
            );
            return;
        }
        if items.is_empty() {
            let e = spawn_empty_state(
                c,
                theme,
                host,
                "studio.problems.empty",
                Icon::Success,
                "No problems",
                "Errors and warnings from the build, scripts, scenes, assets and shaders show up here.",
                None,
            );
            c.entity(e).insert(Name::new("studio.problems.empty"));
            return;
        }
        if visible.is_empty() {
            let e = spawn_empty_state(
                c,
                theme,
                host,
                "studio.problems.nomatch",
                Icon::Filter,
                "Nothing matches",
                "Every problem is hidden by the filters above.",
                None,
            );
            c.entity(e).insert(Name::new("studio.problems.nomatch"));
            return;
        }
        let scroll = ui::scroll_area(c, host);
        // the summary line
        let (e, w) = visible.iter().fold((0, 0), |(e, w), &n| {
            if items[n].severity == Sevr::Error {
                (e + 1, w)
            } else {
                (e, w + 1)
            }
        });
        let mut text = format!(
            "{e} error{}, {w} warning{}",
            if e == 1 { "" } else { "s" },
            if w == 1 { "" } else { "s" }
        );
        if visible.len() != items.len() {
            text.push_str(&format!(" · {} of {} shown", visible.len(), items.len()));
        }
        let head = ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            text,
        );
        c.entity(head).insert(Name::new("studio.problems.summary"));
        if by_file_on {
            for (file, ixs) in by_file(&items, &visible) {
                let h = ui::hbox(c, scroll, 6.0);
                c.entity(h).insert((
                    Node {
                        padding: UiRect::new(
                            Val::Px(4.0),
                            Val::Px(4.0),
                            Val::Px(8.0),
                            Val::Px(2.0),
                        ),
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(6.0),
                        ..default()
                    },
                    Name::new("studio.problems.file"),
                ));
                ui::icon(c, theme, h, Icon::File, 12.0, token::TEXT_SECONDARY);
                let name = if file.is_empty() {
                    "No file".to_string()
                } else {
                    file
                };
                let l = ui::label(
                    c,
                    theme,
                    h,
                    TextRole::SmallStrong,
                    token::TEXT_PRIMARY,
                    name.clone(),
                );
                c.entity(l).insert(Name::new(format!("file {name}")));
                ui::label(
                    c,
                    theme,
                    h,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    ixs.len().to_string(),
                );
                for n in ixs {
                    spawn_row(c, theme, scroll, &items[n], false, selected.as_deref());
                }
            }
        } else {
            for &n in &visible {
                spawn_row(c, theme, scroll, &items[n], true, selected.as_deref());
            }
        }
    });
}

fn set_button_text(world: &mut World, button: Entity, text: &str) {
    let kids: Vec<Entity> = world
        .get::<Children>(button)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        if let Some(mut t) = world.get_mut::<Text>(k)
            && !t
                .0
                .chars()
                .next()
                .is_some_and(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
            && t.0 != text
        {
            t.0 = text.to_string();
        }
    }
}

fn sev_look(s: Sevr) -> (Icon, bevy::feathers::theme::ThemeToken) {
    match s {
        Sevr::Error => (Icon::Error, token::STATUS_ERROR),
        Sevr::Warning => (Icon::Warning, token::STATUS_WARNING),
    }
}

fn spawn_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    it: &Item,
    show_file: bool,
    selected: Option<&str>,
) {
    let ident = it.ident();
    let open = selected == Some(ident.as_str());
    let row = ui::action_row(
        c,
        theme,
        parent,
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(26.0),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
    );
    c.entity(row).insert((
        PRow(ident.clone()),
        Name::new("studio.problems.row"),
        BackgroundColor(if open {
            theme.color(token::SURFACE_HIGH)
        } else {
            Color::NONE
        }),
    ));
    let (icon, col) = sev_look(it.severity);
    let ic = ui::icon(c, theme, row, icon, 14.0, col);
    c.entity(ic).insert(Node {
        flex_shrink: 0.0,
        ..default()
    });
    // the message takes what is left and clips
    let msg = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let m = ui::label(
        c,
        theme,
        msg,
        TextRole::Small,
        token::TEXT_PRIMARY,
        it.message.clone(),
    );
    c.entity(m).insert(Name::new("message"));
    if it.count > 1 {
        ui::label(
            c,
            theme,
            row,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("×{}", it.count),
        );
    }
    ui::label(
        c,
        theme,
        row,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        it.source.label(),
    );
    let place = match (show_file, it.line, it.col) {
        (true, _, _) => it.place(),
        (false, Some(l), Some(col)) => Some(format!("line {l}:{col}")),
        (false, Some(l), None) => Some(format!("line {l}")),
        _ => None,
    };
    if let Some(p) = place {
        let l = ui::label(c, theme, row, TextRole::MonoSmall, token::TEXT_SECONDARY, p);
        c.entity(l).insert(Name::new("place"));
    }
    if open {
        spawn_card(c, theme, parent, it, &ident);
    }
}

fn spawn_card(c: &mut Commands, theme: &PrismTheme, parent: Entity, it: &Item, ident: &str) {
    let card = c
        .spawn((
            Node {
                width: Val::Percent(100.0),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                margin: UiRect::bottom(Val::Px(4.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            Name::new("studio.problems.card"),
            ChildOf(parent),
        ))
        .id();
    let head = ui::hbox(c, card, 8.0);
    ui::label(
        c,
        theme,
        head,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        it.owner.clone(),
    );
    if it.quarantined {
        ui::chip(
            c,
            theme,
            head,
            Icon::Lock,
            "quarantine",
            token::STATUS_ERROR,
        );
    }
    // the message, wrapped (the row keeps one line)
    c.spawn((
        Text::new(it.message.clone()),
        theme.text(TextRole::Body),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        TextLayout {
            linebreak: LineBreak::WordBoundary,
            ..default()
        },
        Node {
            width: Val::Percent(100.0),
            ..default()
        },
        ChildOf(card),
    ));
    if it.quarantined {
        ui::label(
            c,
            theme,
            card,
            TextRole::Small,
            token::TEXT_SECONDARY,
            "The owner is in quarantine; the app keeps running.",
        );
    }
    let actions = c
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                width: Val::Percent(100.0),
                row_gap: Val::Px(6.0),
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    let mut first = true;
    let mut button =
        |c: &mut Commands, id: &str, label: String, icon: Icon, a: Act, ghost: bool| {
            let kind = if ghost {
                ButtonKind::Ghost
            } else if first {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            if !ghost {
                first = false;
            }
            let b = spawn_button(
                c,
                theme,
                actions,
                id.to_string(),
                &label,
                Some(icon),
                None,
                kind,
                Pillar::Tools,
            );
            c.entity(b)
                .insert((PAct(ident.to_string(), a), Name::new(id.to_string())));
        };
    if let Some(f) = &it.fix {
        button(
            c,
            "studio.problems.fix",
            fix_label(f),
            Icon::Bolt,
            Act::Fix,
            false,
        );
    }
    if it.entity.is_some() {
        button(
            c,
            "studio.problems.select",
            "Select entity".into(),
            Icon::Cube,
            Act::Select,
            false,
        );
    }
    if it.source == Source::Graph {
        let label = if it.node.is_some() {
            "Select node"
        } else {
            "Open graph"
        };
        button(
            c,
            "studio.problems.node",
            label.into(),
            Icon::Nodes,
            Act::Node,
            false,
        );
    } else if let Some(f) = &it.file {
        let label = match it.line {
            Some(l) => format!("Open {f}:{l}"),
            None => format!("Open {f}"),
        };
        button(
            c,
            "studio.problems.open",
            label,
            Icon::Code,
            Act::Open,
            false,
        );
    }
    if it.raw_file.is_some() && it.line.is_some() && it.source != Source::Graph {
        button(
            c,
            "studio.problems.external",
            "External editor".into(),
            Icon::ExternalLink,
            Act::External,
            true,
        );
    }
    if it.quarantined
        && let Some(name) = it.owner.strip_prefix("material ")
    {
        button(
            c,
            "studio.problems.restore",
            "Restore".into(),
            Icon::Refresh,
            Act::Restore(name.to_string()),
            false,
        );
    }
    button(
        c,
        "studio.problems.copy",
        "Copy".into(),
        Icon::Copy,
        Act::Copy,
        true,
    );
    // the whole diagnostic (when it says more than the line above)
    if it.detail.trim() == it.message.trim() {
        return;
    }
    let body = c
        .spawn((
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(8.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_BASE)),
            ChildOf(card),
        ))
        .id();
    for l in it.detail.lines().take(CARD_LINES) {
        c.spawn((
            Text::new(l),
            theme.text(TextRole::MonoSmall),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            ChildOf(body),
        ));
    }
}

/// The label of a graph fix button.
fn fix_label(f: &Fix) -> String {
    match f {
        Fix::RouteThroughCustom { .. } => "Fix: route through custom".into(),
        Fix::SetNormalSpaceWorld => "Fix: normal space World".into(),
        Fix::SetSwizzle { mask, .. } => format!("Fix: use {mask}"),
    }
}

/// What a graph fix button sends.
fn fix_command(f: &Fix) -> NodesPanelCommand {
    match f {
        Fix::RouteThroughCustom { node } => {
            NodesPanelCommand::RouteThroughCustom { node: node.clone() }
        }
        Fix::SetNormalSpaceWorld => NodesPanelCommand::SetNormalSpace {
            space: prism_nodes::NormalSpace::World,
        },
        Fix::SetSwizzle { node, mask } => NodesPanelCommand::SetOp {
            node: node.clone(),
            op: prism_nodes::Op::Swizzle(mask.clone()),
        },
    }
}

// ---- what the controls do ---------------------------------------------------------------------

fn on_search(ev: On<SearchChanged>, fields: Query<(), With<PSearch>>, mut p: ResMut<Problems>) {
    if fields.get(ev.entity).is_ok() && p.search != ev.text {
        p.search = ev.text.clone();
        p.touch();
    }
}

fn on_chip(ev: On<ValueChange<bool>>, chips: Query<&PChip>, mut p: ResMut<Problems>) {
    let Ok(k) = chips.get(ev.source) else { return };
    match k {
        PChip::Errors => p.show_errors = ev.value,
        PChip::Warnings => p.show_warnings = ev.value,
        PChip::ByFile => p.by_file = ev.value,
    }
    p.touch();
}

/// The Source menu: the entries of the sources, with how many problems each has.
pub fn source_items(p: &Problems) -> Vec<MenuItem> {
    let mut v: Vec<MenuItem> = vec![
        {
            let e = MenuEntry::new("src:all", format!("All sources ({})", p.items.len()));
            MenuItem::from(if p.source.is_none() {
                e.icon(Icon::Check)
            } else {
                e
            })
        },
        MenuItem::Separator,
    ];
    for (s, n) in p.per_source() {
        if n == 0 && p.source != Some(s) {
            continue;
        }
        let e = MenuEntry::new(format!("src:{}", s.label()), format!("{} ({n})", s.label()));
        v.push(if p.source == Some(s) {
            e.icon(Icon::Check).into()
        } else {
            e.into()
        });
    }
    v
}

fn on_activate(
    ev: On<Activate>,
    rows: Query<&PRow>,
    acts: Query<&PAct>,
    source: Query<(), With<PSourceButton>>,
    clear: Query<(), With<PClear>>,
    mut commands: Commands,
) {
    let e = ev.entity;
    if let Ok(PRow(ident)) = rows.get(e) {
        let ident = ident.clone();
        commands.queue(move |w: &mut World| {
            let (item, was_open) = {
                let p = w.resource::<Problems>();
                (
                    p.items.iter().find(|i| i.ident() == ident).cloned(),
                    p.selected.as_deref() == Some(ident.as_str()),
                )
            };
            let Some(item) = item else { return };
            // a click on the open row closes its card; on another, opens that one and goes there
            w.resource_mut::<Problems>()
                .select((!was_open).then(|| ident.clone()));
            if !was_open {
                navigate(w, &item);
            }
        });
    } else if let Ok(PAct(ident, act)) = acts.get(e) {
        let (ident, act) = (ident.clone(), act.clone());
        commands.queue(move |w: &mut World| {
            let item = w
                .resource::<Problems>()
                .items
                .iter()
                .find(|i| i.ident() == ident)
                .cloned();
            if let Some(item) = item {
                run(w, &item, act);
            }
        });
    } else if source.get(e).is_ok() {
        commands.queue(move |w: &mut World| {
            let items = source_items(w.resource::<Problems>());
            crate::details_ui::open_below(w, e, items, false);
        });
    } else if clear.get(e).is_ok() {
        commands.queue(|w: &mut World| {
            w.write_message(InspectorCommand::ClearErrors);
        });
    }
}

fn on_source_chosen(
    ev: On<MenuChosen>,
    buttons: Query<(), With<PSourceButton>>,
    mut p: ResMut<Problems>,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let Some(id) = ev.id.strip_prefix("src:") else {
        return;
    };
    p.source = Source::ALL.iter().copied().find(|s| s.label() == id);
    p.touch();
}

/// Goes where the problem is: the file at its line, or the entity.
pub fn navigate(w: &mut World, it: &Item) {
    if let Some(id) = &it.entity {
        w.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: id.clone(),
            extend: false,
            range: false,
        }));
        return;
    }
    if it.source == Source::Graph {
        run(w, it, Act::Node);
        return;
    }
    let Some(rel) = it.file.clone() else { return };
    if it.source == Source::Script
        && let Some(line) = it.line
    {
        w.write_message(StudioCommand::ScriptGoto {
            rel,
            line: line as usize,
            col: it.col.unwrap_or(1) as usize,
        });
        return;
    }
    w.write_message(StudioCommand::OpenDocument {
        rel,
        line: it.line.map(|l| l as usize),
    });
}

fn run(w: &mut World, it: &Item, act: Act) {
    match act {
        Act::Open => {
            let mut open = it.clone();
            open.entity = None;
            navigate(w, &open);
        }
        Act::External => {
            if let (Some(f), Some(l)) = (it.raw_file.clone(), it.line) {
                w.write_message(InspectorCommand::OpenInEditor {
                    file: f.into(),
                    line: l,
                    col: it.col.unwrap_or(1),
                });
            }
        }
        Act::Select => {
            if let Some(id) = &it.entity {
                w.write_message(StudioCommand::Scene(SceneCmd::Select {
                    id: id.clone(),
                    extend: false,
                    range: false,
                }));
            }
        }
        Act::Fix => {
            if let Some(f) = &it.fix {
                w.write_message(fix_command(f));
            }
        }
        Act::Node => {
            let here = w
                .get_resource::<GraphEditor>()
                .and_then(|e| e.current().map(|s| s.path.clone()));
            let file = it.raw_file.clone();
            match (&it.node, here.is_some() && here == file) {
                (Some(n), true) => {
                    w.write_message(NodesPanelCommand::Select {
                        nodes: vec![n.clone()],
                        extend: false,
                    });
                    w.write_message(
                        bevy_prism::inspector::panels::nodes::NodesUiCommand::Frame {
                            node: n.clone(),
                        },
                    );
                }
                _ => {
                    if let Some(f) = &file {
                        w.write_message(NodesPanelCommand::Open { path: f.clone() });
                    }
                }
            }
            w.write_message(InspectorUiCommand::Show(Panel::Nodes));
        }
        Act::Restore(name) => {
            w.write_message(InspectorCommand::RestoreMaterials(Some(name)));
        }
        Act::Copy => {
            let text = format!(
                "{}\n{}\n{}",
                it.place().unwrap_or_default(),
                it.message,
                it.detail
            );
            w.resource_scope(|w: &mut World, mut clip: Mut<KitClipboard>| {
                let mut system = w.get_resource_mut::<bevy::clipboard::Clipboard>();
                clip.copy(&text, system.as_deref_mut());
            });
        }
    }
}

// ---- the tab, the status bar ------------------------------------------------------------------

/// The count on the tab: red with errors, amber with only warnings, gone with none.
fn sync_badge(
    p: Res<Problems>,
    theme: Res<PrismTheme>,
    mut badges: Query<(Entity, &mut Node, &mut BackgroundColor), With<ProblemsBadge>>,
    children: Query<&Children>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
) {
    let (e, w) = p.totals();
    for (badge, mut node, mut bg) in &mut badges {
        let want = if e + w == 0 {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != want {
            node.display = want;
        }
        let tone = if e > 0 {
            token::STATUS_ERROR
        } else {
            token::STATUS_WARNING
        };
        let colour = theme.color(&tone).with_alpha(0.22);
        if bg.0 != colour {
            bg.0 = colour;
        }
        for k in children.iter_descendants(badge) {
            if let Ok((mut t, mut c)) = texts.get_mut(k) {
                let s = (e + w).to_string();
                if t.0 != s {
                    t.0 = s;
                }
                let ink = theme.color(&tone);
                if c.0 != ink {
                    c.0 = ink;
                }
            }
        }
    }
}

/// The status bar's counter: the Studio's total, a click opens the panel. Prism's own counts only
/// its log, so it is hidden.
fn status(p: Res<Problems>, mut host: ResMut<HostStatus>, studio: Res<Studio>) {
    if !studio.is_open() {
        host.remove("studio.problems");
        return;
    }
    let (e, w) = p.totals();
    let (text, tone) = match (e, w) {
        (0, 0) => ("0".to_string(), StatusTone::Neutral),
        (e, 0) => (e.to_string(), StatusTone::Error),
        (0, w) => (w.to_string(), StatusTone::Warning),
        (e, w) => (format!("{e} · {w}"), StatusTone::Error),
    };
    let plural = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    host.set(
        StatusItem::new("studio.problems", text)
            .icon(if e > 0 { Icon::Error } else { Icon::Warning })
            .tone(tone)
            .tooltip(
                "Problems",
                format!(
                    "{}, {}. Click to open the list.",
                    plural(e, "error"),
                    plural(w, "warning")
                ),
            )
            .opens(pages::PROBLEMS)
            .order(-10),
    );
}

fn hide_prism_counter(mut buttons: Query<(&ShellButton, &mut Node)>) {
    for (b, mut n) in &mut buttons {
        if b.0 == ShellAction::Problems && n.display != Display::None {
            n.display = Display::None;
        }
    }
}

/// Registers the resource, the observers and the systems.
pub fn plugin(app: &mut App) {
    app.init_resource::<Problems>()
        .add_observer(on_search)
        .add_observer(on_chip)
        .add_observer(on_activate)
        .add_observer(on_source_chosen)
        .add_systems(
            Update,
            (
                refresh,
                sync_list,
                (sync_badge, status).run_if(resource_changed::<Problems>),
                hide_prism_counter,
            )
                .chain()
                .after(crate::scene_ui::sync),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(source: Source, sev: Sevr, msg: &str, file: Option<&str>, line: u32) -> Item {
        Item {
            source,
            severity: sev,
            owner: "o".into(),
            message: msg.into(),
            detail: msg.into(),
            file: file.map(Into::into),
            raw_file: file.map(Into::into),
            line: Some(line),
            col: None,
            count: 1,
            quarantined: false,
            entity: None,
            node: None,
            fix: None,
            log: None,
        }
    }

    fn sample() -> Problems {
        Problems {
            items: vec![
                item(
                    Source::Script,
                    Sevr::Error,
                    "bad type",
                    Some("scripts/a.gobo"),
                    3,
                ),
                item(
                    Source::Build,
                    Sevr::Warning,
                    "unused",
                    Some("src/lib.rs"),
                    9,
                ),
                item(
                    Source::Script,
                    Sevr::Warning,
                    "shadowed",
                    Some("scripts/a.gobo"),
                    1,
                ),
                item(Source::Scene, Sevr::Error, "missing prefab", None, 0),
            ],
            ..Problems::default()
        }
    }

    #[test]
    fn totals_count_errors_and_warnings() {
        assert_eq!(sample().totals(), (2, 2));
    }

    #[test]
    fn the_filters_combine() {
        let mut p = sample();
        p.show_warnings = false;
        assert_eq!(p.visible(), vec![0, 3]);
        p.source = Some(Source::Script);
        assert_eq!(p.visible(), vec![0]);
        p.source = None;
        p.show_warnings = true;
        p.search = "UNUSED lib".into();
        assert_eq!(p.visible(), vec![1]);
    }

    #[test]
    fn groups_go_by_file_errors_first_and_no_file_last() {
        let p = sample();
        let g = by_file(&p.items, &p.visible());
        let names: Vec<&str> = g.iter().map(|(f, _)| f.as_str()).collect();
        assert_eq!(names, vec!["scripts/a.gobo", "src/lib.rs", ""]);
        // inside a file the error is before the warning
        assert_eq!(g[0].1, vec![0, 2]);
    }

    #[test]
    fn the_same_problem_keeps_its_identity() {
        let a = item(Source::Script, Sevr::Error, "x", Some("f"), 3);
        let mut b = a.clone();
        b.count = 5;
        assert_eq!(a.ident(), b.ident());
        b.line = Some(4);
        assert_ne!(a.ident(), b.ident());
    }
}
