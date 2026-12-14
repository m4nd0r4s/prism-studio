//! The **array tool** (I9): the panel over the viewport that lays out copies of the selected entity
//! (or prefab instance) in a grid, around a circle or an arc, or along a path, with a live preview
//! (`viewport/array_preview.rs`) and one undo step on **Apply** (`prism_studio_core::array`).
//!
//! The state lives in [`Studio::array`]; a number field writes it through [`ArrayCmd::Set`] without
//! rebuilding the panel (so a scrub is not interrupted), and the panel is built again only when
//! its *shape* changes (the mode, the numbering switch, the path's points, the entity).
//!
//! ```text
//! ┌ Array · Enemy 1.1                  × ┐
//! │ [Grid][Circle][Arc][Path]            │
//! │ Rows 3  Columns 4                    │
//! │ Spacing X 1.2  Spacing Y -0.9        │
//! │ Plane [XY][XZ]                       │
//! │ Name  Enemy                          │
//! │ Number  (·) Enemy.col  [Col][Row][#] │
//! │ 12 in all            [Cancel][Apply] │
//! └──────────────────────────────────────┘
//! ```

use std::hash::{DefaultHasher, Hash, Hasher};

use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, EnumSpec, NotesChanged, NumberSpec, Tooltip, spawn_enum_field, spawn_notes_field,
    spawn_number_field, spawn_toggle_field,
};
use prism_studio_core::array::{self, ArraySpec, By, Numbering, Plane, Shape};

use crate::commands::{Effect, StudioCommand};
use crate::model::Studio;
use crate::scene_model::SceneCmd;
use crate::ui;
use crate::viewport::ViewportSurface;

/// The layout the panel edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    /// Rows and columns.
    #[default]
    Grid,
    /// All the way round.
    Circle,
    /// Part of the way round.
    Arc,
    /// Along a polyline.
    Path,
}

impl Mode {
    /// Every mode, in panel order.
    pub const ALL: [Mode; 4] = [Mode::Grid, Mode::Circle, Mode::Arc, Mode::Path];

    /// The label.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Grid => "Grid",
            Mode::Circle => "Circle",
            Mode::Arc => "Arc",
            Mode::Path => "Path",
        }
    }
}

/// A number of the panel.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrayField {
    /// Rows of the grid.
    Rows,
    /// Columns of the grid.
    Cols,
    /// Distance between columns.
    Dx,
    /// Distance between rows.
    Dy,
    /// Copies on a circle, an arc or a path.
    Count,
    /// The radius.
    Radius,
    /// Where the entity is on the circle, degrees.
    Start,
    /// How far an arc goes, degrees.
    Sweep,
    /// Added to the column (or the index) in names, ids and the numbered field.
    First,
    /// Added to the row in names and ids.
    FirstRow,
}

/// What the panel and the viewport ask of the tool.
#[derive(Clone, Debug, PartialEq)]
pub enum ArrayCmd {
    /// Open the panel on the selected entity.
    Open,
    /// Close it without a change.
    Close,
    /// Choose the layout.
    SetMode(Mode),
    /// A number.
    Set(ArrayField, f32),
    /// The plane.
    SetPlane(Plane),
    /// Which number of a cell the numbered field gets.
    SetBy(By),
    /// The numbered field on or off.
    ToggleNumbering,
    /// Clicks in the viewport add path points (or not).
    TogglePick,
    /// A path point, as an offset from the entity.
    AddPoint([f32; 2]),
    /// Remove the path's points.
    ClearPoints,
    /// Make the copies: one undo step.
    Apply,
}

/// The tool's state.
#[derive(Clone, Debug)]
pub struct ArrayTool {
    /// The panel is open (and the viewport draws the preview).
    pub open: bool,
    /// The layout.
    pub mode: Mode,
    /// Rows of the grid.
    pub rows: u32,
    /// Columns of the grid.
    pub cols: u32,
    /// Distance between columns.
    pub dx: f32,
    /// Distance between rows.
    pub dy: f32,
    /// Copies on a circle, an arc or a path.
    pub count: u32,
    /// The radius.
    pub radius: f32,
    /// Where the entity is on the circle, degrees.
    pub start_deg: f32,
    /// How far an arc goes, degrees.
    pub sweep_deg: f32,
    /// The path's points, offsets from the entity.
    pub points: Vec<[f32; 2]>,
    /// The plane.
    pub plane: Plane,
    /// The shared name; empty: the entity's own.
    pub name: String,
    /// A field is numbered from the cells.
    pub number_on: bool,
    /// `Component.field`.
    pub number_target: String,
    /// Which number.
    pub number_by: By,
    /// Added to the column (or index) in names, ids and the numbered field.
    pub start: i64,
    /// Added to the row in names and ids.
    pub row_start: i64,
    /// A click in the viewport adds a path point.
    pub picking: bool,
    /// The entity the panel is open on.
    pub entity: Option<String>,
}

impl Default for ArrayTool {
    fn default() -> Self {
        ArrayTool {
            open: false,
            mode: Mode::Grid,
            rows: 3,
            cols: 4,
            dx: 1.2,
            dy: -0.9,
            count: 8,
            radius: 3.0,
            start_deg: 90.0,
            sweep_deg: 180.0,
            points: Vec::new(),
            plane: Plane::Xy,
            name: String::new(),
            number_on: false,
            number_target: String::new(),
            number_by: By::Col,
            start: 0,
            row_start: 0,
            picking: false,
            entity: None,
        }
    }
}

impl ArrayTool {
    /// The layout as the core takes it.
    pub fn shape(&self) -> Shape {
        match self.mode {
            Mode::Grid => Shape::Grid {
                rows: self.rows,
                cols: self.cols,
                dx: self.dx,
                dy: self.dy,
            },
            Mode::Circle => Shape::Arc {
                count: self.count,
                radius: self.radius,
                start_deg: self.start_deg,
                sweep_deg: 360.0,
            },
            Mode::Arc => Shape::Arc {
                count: self.count,
                radius: self.radius,
                start_deg: self.start_deg,
                sweep_deg: self.sweep_deg,
            },
            Mode::Path => Shape::Path {
                count: self.count,
                points: self.points.clone(),
            },
        }
    }

    /// How many entities the array makes in all (the entity included).
    pub fn total(&self) -> usize {
        array::cells(&self.shape()).len()
    }

    /// The numbering, if it is on and typed right.
    pub fn numbering(&self) -> Option<Numbering> {
        if !self.number_on {
            return None;
        }
        Numbering::parse(&self.number_target, self.number_by)
    }
}

impl Studio {
    /// Runs a command of the array tool.
    pub fn run_array(&mut self, cmd: ArrayCmd, fx: &mut Vec<Effect>) {
        match cmd {
            ArrayCmd::Open => {
                self.sync_scene();
                let Some(id) = self.scene.primary().map(str::to_string) else {
                    fx.push(crate::commands::toast_err(
                        "Nothing to array",
                        "Select an entity or a prefab instance first.",
                    ));
                    return;
                };
                let in_doc = self
                    .scene
                    .source
                    .as_ref()
                    .is_some_and(|s| s.get(&id).is_some());
                if !in_doc {
                    fx.push(crate::commands::toast_err(
                        "Cannot array this",
                        "An entity inside a prefab is a change to the prefab: open the prefab to array it.",
                    ));
                    return;
                }
                self.array.open = true;
                self.array.entity = Some(id);
                self.array.picking = false;
            }
            ArrayCmd::Close => {
                self.array.open = false;
                self.array.picking = false;
            }
            ArrayCmd::SetMode(m) => {
                self.array.mode = m;
                if m == Mode::Path && self.array.points.is_empty() {
                    // a line to start from, so the preview shows at once
                    self.array.points = vec![[6.0, 0.0]];
                }
                if m != Mode::Path {
                    self.array.picking = false;
                }
            }
            ArrayCmd::Set(f, v) => {
                let a = &mut self.array;
                let n = |v: f32, lo: f32| v.round().max(lo) as u32;
                match f {
                    ArrayField::Rows => a.rows = n(v, 1.0).min(200),
                    ArrayField::Cols => a.cols = n(v, 1.0).min(200),
                    ArrayField::Dx => a.dx = v,
                    ArrayField::Dy => a.dy = v,
                    ArrayField::Count => a.count = n(v, 2.0).min(array::MAX_CELLS as u32),
                    ArrayField::Radius => a.radius = v.max(0.0),
                    ArrayField::Start => a.start_deg = v,
                    ArrayField::Sweep => a.sweep_deg = v.clamp(-360.0, 360.0),
                    ArrayField::First => a.start = v.round() as i64,
                    ArrayField::FirstRow => a.row_start = v.round() as i64,
                }
            }
            ArrayCmd::SetPlane(p) => self.array.plane = p,
            ArrayCmd::SetBy(b) => self.array.number_by = b,
            ArrayCmd::ToggleNumbering => self.array.number_on = !self.array.number_on,
            ArrayCmd::TogglePick => self.array.picking = !self.array.picking,
            ArrayCmd::AddPoint(p) => self.array.points.push(p),
            ArrayCmd::ClearPoints => self.array.points.clear(),
            ArrayCmd::Apply => {
                let Some(id) = self.array.entity.clone().filter(|_| self.array.open) else {
                    return;
                };
                if self.array.number_on && self.array.numbering().is_none() {
                    fx.push(crate::commands::toast_err(
                        "Numbered field",
                        "Write it as Component.field, for example Enemy.col.",
                    ));
                    return;
                }
                let origin = self
                    .scene
                    .scene
                    .as_ref()
                    .and_then(|s| array::translation_of(s, &id))
                    .unwrap_or([0.0; 3]);
                let spec = ArraySpec {
                    shape: self.array.shape(),
                    plane: self.array.plane,
                    name: Some(self.array.name.clone()).filter(|n| !n.trim().is_empty()),
                    numbering: self.array.numbering(),
                    start: self.array.start,
                    row_start: self.array.row_start,
                    origin,
                };
                self.array.open = false;
                self.array.picking = false;
                self.run_scene(SceneCmd::ArrayApply { id, spec }, fx);
            }
        }
    }
}

// ---- the panel -------------------------------------------------------------------------------

/// The panel's root.
#[derive(Component)]
pub struct ArrayPanel(u64);

/// A text field of the panel.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArrayText {
    Name,
    Target,
}

/// An enum control of the panel.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArrayEnum {
    Mode,
    Plane,
    By,
}

/// The numbering switch.
#[derive(Component)]
pub(crate) struct ArrayToggle;

/// The "n in all" line: kept in line with the numbers without rebuilding the panel.
#[derive(Component)]
pub(crate) struct ArraySummary;

/// What the panel's build depends on (anything else is a field's own value).
fn key(studio: &Studio, stage: Entity) -> u64 {
    let a = &studio.array;
    let mut h = DefaultHasher::new();
    stage.hash(&mut h);
    (a.open, a.mode, a.number_on, a.picking, a.points.len()).hash(&mut h);
    (
        a.plane == Plane::Xz,
        a.number_by.label(),
        a.entity.as_deref(),
    )
        .hash(&mut h);
    h.finish()
}

/// Builds the panel when the tool opens, again when its shape changes or the viewport is rebuilt,
/// and removes it when the tool closes.
fn sync_panel(
    mut c: Commands,
    studio: Res<Studio>,
    theme: Res<PrismTheme>,
    surfaces: Query<&ChildOf, With<ViewportSurface>>,
    panels: Query<(Entity, &ArrayPanel)>,
) {
    let stage = surfaces.iter().next().map(|p| p.parent());
    let want = stage.filter(|_| studio.array.open);
    match (want, panels.iter().next()) {
        (None, None) => {}
        (None, Some(_)) => {
            for (e, _) in &panels {
                c.entity(e).despawn();
            }
        }
        (Some(stage), existing) => {
            let k = key(&studio, stage);
            if existing.is_some_and(|(_, p)| p.0 == k) {
                return;
            }
            for (e, _) in &panels {
                c.entity(e).despawn();
            }
            build(&mut c, &theme, stage, &studio, k);
        }
    }
}

fn row(c: &mut Commands, theme: &PrismTheme, parent: Entity, label: &str) -> Entity {
    let r = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                min_height: Val::Px(26.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    c.spawn((
        Node {
            width: Val::Px(74.0),
            flex_shrink: 0.0,
            ..default()
        },
        Text::new(label),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        ChildOf(r),
    ));
    r
}

fn num(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    f: ArrayField,
    label: &str,
    value: f32,
    spec: NumberSpec,
) {
    let r = row(c, theme, parent, label);
    let id = format!("studio.array.{}", format!("{f:?}").to_lowercase());
    let e = spawn_number_field(c, theme, r, id, spec, value);
    c.entity(e).insert((
        f,
        Node {
            flex_grow: 1.0,
            min_width: Val::Px(90.0),
            ..default()
        },
    ));
}

fn spec(min: f32, max: f32, step: f32, precision: usize, unit: Option<&'static str>) -> NumberSpec {
    NumberSpec {
        min: Some(min),
        max: Some(max),
        step: Some(step),
        precision,
        unit,
        pillar: Pillar::Tools,
        ..default()
    }
}

/// A spec with no limits.
fn free(step: f32, precision: usize, unit: Option<&'static str>) -> NumberSpec {
    NumberSpec {
        min: None,
        max: None,
        ..spec(0.0, 0.0, step, precision, unit)
    }
}

fn build(c: &mut Commands, theme: &PrismTheme, stage: Entity, studio: &Studio, k: u64) {
    let a = &studio.array;
    let name = a
        .entity
        .as_deref()
        .and_then(|id| studio.scene.source.as_ref()?.get(id))
        .map_or_else(String::new, |e| e.name.clone());
    let panel = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(10.0),
                top: Val::Px(58.0),
                width: Val::Px(286.0),
                max_width: Val::Percent(96.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.98)),
            BorderColor::all(theme.color(token::BORDER_DEFAULT)),
            ArrayPanel(k),
            ui::tid("studio.array"),
            Name::new("studio.array"),
            ChildOf(stage),
        ))
        .id();
    // header
    let head = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    ui::icon(c, theme, head, Icon::Grid, 14.0, token::ACCENT_TOOLS);
    let t = ui::label(
        c,
        theme,
        head,
        TextRole::SmallStrong,
        token::TEXT_PRIMARY,
        format!("Array \u{b7} {name}"),
    );
    c.entity(t).insert(Node {
        flex_grow: 1.0,
        min_width: Val::Px(0.0),
        overflow: Overflow::clip(),
        ..default()
    });
    let close = ui::button(
        c,
        theme,
        head,
        "studio.array.close",
        "",
        Some(Icon::Close),
        None,
        ButtonKind::Ghost,
        StudioCommand::Array(ArrayCmd::Close),
        true,
    );
    c.entity(close)
        .insert(Tooltip::new("Close without a change"));
    // mode
    let m = spawn_enum_field(
        c,
        theme,
        panel,
        "studio.array.mode",
        EnumSpec::new(Mode::ALL.iter().map(|m| m.label())),
        Mode::ALL.iter().position(|m| *m == a.mode).unwrap_or(0),
    );
    c.entity(m).insert(ArrayEnum::Mode);
    let count = |c: &mut Commands| {
        num(
            c,
            theme,
            panel,
            ArrayField::Count,
            "Copies",
            a.count as f32,
            NumberSpec {
                default: Some(8.0),
                ..spec(2.0, 2000.0, 1.0, 0, None)
            },
        );
    };
    match a.mode {
        Mode::Grid => {
            let whole = |d: f32| NumberSpec {
                default: Some(d),
                ..spec(1.0, 200.0, 1.0, 0, None)
            };
            num(
                c,
                theme,
                panel,
                ArrayField::Rows,
                "Rows",
                a.rows as f32,
                whole(3.0),
            );
            num(
                c,
                theme,
                panel,
                ArrayField::Cols,
                "Columns",
                a.cols as f32,
                whole(4.0),
            );
            num(
                c,
                theme,
                panel,
                ArrayField::Dx,
                "Spacing X",
                a.dx,
                free(0.1, 2, None),
            );
            num(
                c,
                theme,
                panel,
                ArrayField::Dy,
                "Spacing Y",
                a.dy,
                free(0.1, 2, None),
            );
        }
        Mode::Circle | Mode::Arc => {
            count(c);
            num(
                c,
                theme,
                panel,
                ArrayField::Radius,
                "Radius",
                a.radius,
                spec(0.0, 1000.0, 0.25, 2, None),
            );
            num(
                c,
                theme,
                panel,
                ArrayField::Start,
                "Start",
                a.start_deg,
                free(5.0, 1, Some("\u{b0}")),
            );
            if a.mode == Mode::Arc {
                num(
                    c,
                    theme,
                    panel,
                    ArrayField::Sweep,
                    "Sweep",
                    a.sweep_deg,
                    spec(-360.0, 360.0, 5.0, 1, Some("\u{b0}")),
                );
            }
        }
        Mode::Path => {
            count(c);
            let r = row(c, theme, panel, "Points");
            ui::label(
                c,
                theme,
                r,
                TextRole::Caption,
                token::TEXT_PRIMARY,
                format!("{}", a.points.len()),
            );
            let pick = ui::button(
                c,
                theme,
                r,
                "studio.array.pick",
                if a.picking { "Done" } else { "Click to add" },
                Some(Icon::Plus),
                None,
                if a.picking {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                },
                StudioCommand::Array(ArrayCmd::TogglePick),
                true,
            );
            c.entity(pick).insert(Tooltip::new(
                "While on, each click in the viewport adds a point to the path",
            ));
            let clear = ui::button(
                c,
                theme,
                r,
                "studio.array.clear",
                "Clear",
                None,
                None,
                ButtonKind::Ghost,
                StudioCommand::Array(ArrayCmd::ClearPoints),
                true,
            );
            c.entity(clear).insert(Tooltip::new("Remove every point"));
        }
    }
    // plane
    let r = row(c, theme, panel, "Plane");
    let p = spawn_enum_field(
        c,
        theme,
        r,
        "studio.array.plane",
        EnumSpec::new([Plane::Xy.label(), Plane::Xz.label()]),
        usize::from(a.plane == Plane::Xz),
    );
    c.entity(p).insert(ArrayEnum::Plane);
    // name
    let r = row(c, theme, panel, "Name");
    let shown = if a.name.is_empty() {
        array::base_name(&name)
    } else {
        a.name.clone()
    };
    let n = spawn_notes_field(c, theme, r, "studio.array.name".to_string(), &shown, 1.0);
    c.entity(n).insert((
        ArrayText::Name,
        Node {
            flex_grow: 1.0,
            ..default()
        },
    ));
    // numbering
    let r = row(c, theme, panel, "Number");
    let t = spawn_toggle_field(
        c,
        theme,
        r,
        "studio.array.numbering",
        a.number_on,
        Some(false),
        Pillar::Tools,
    );
    c.entity(t).insert((
        ArrayToggle,
        Tooltip::new("Write the column, row or index of each copy into a number field"),
    ));
    if a.number_on {
        let f = spawn_notes_field(
            c,
            theme,
            r,
            "studio.array.target".to_string(),
            &a.number_target,
            1.0,
        );
        c.entity(f).insert((
            ArrayText::Target,
            Tooltip::new("Component.field, for example Enemy.col"),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));
        let r = row(c, theme, panel, "From");
        let by = spawn_enum_field(
            c,
            theme,
            r,
            "studio.array.by",
            EnumSpec::new(By::ALL.iter().map(|b| b.label())),
            By::ALL.iter().position(|b| *b == a.number_by).unwrap_or(0),
        );
        c.entity(by).insert(ArrayEnum::By);
    } else {
        ui::label(c, theme, r, TextRole::Caption, token::TEXT_TERTIARY, "off");
    }
    // where the names, ids and numbers start (a second block goes on from the first)
    num(
        c,
        theme,
        panel,
        ArrayField::First,
        if a.mode == Mode::Grid {
            "First col"
        } else {
            "First #"
        },
        a.start as f32,
        free(1.0, 0, None),
    );
    if a.mode == Mode::Grid {
        num(
            c,
            theme,
            panel,
            ArrayField::FirstRow,
            "First row",
            a.row_start as f32,
            free(1.0, 0, None),
        );
    }
    // footer
    let foot = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                margin: UiRect::top(Val::Px(4.0)),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let total = a.total();
    let summary = ui::label(
        c,
        theme,
        foot,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        format!("{total} in all"),
    );
    c.entity(summary).insert((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ui::tid("studio.array.summary"),
        ArraySummary,
    ));
    ui::button(
        c,
        theme,
        foot,
        "studio.array.cancel",
        "Cancel",
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Array(ArrayCmd::Close),
        true,
    );
    let go = ui::button(
        c,
        theme,
        foot,
        "studio.array.apply",
        "Apply",
        None,
        None,
        ButtonKind::Primary,
        StudioCommand::Array(ArrayCmd::Apply),
        total >= 2,
    );
    c.entity(go)
        .insert(Tooltip::new("Make the copies (one undo step)"));
}

fn update_summary(studio: Res<Studio>, mut q: Query<&mut Text, With<ArraySummary>>) {
    let want = format!("{} in all", studio.array.total());
    for mut t in &mut q {
        if t.0 != want {
            t.0 = want.clone();
        }
    }
}

fn on_num(ev: On<ValueChange<f32>>, q: Query<&ArrayField>, mut out: MessageWriter<StudioCommand>) {
    if let Ok(f) = q.get(ev.source) {
        out.write(StudioCommand::Array(ArrayCmd::Set(*f, ev.value)));
    }
}

fn on_enum(
    ev: On<ValueChange<usize>>,
    q: Query<&ArrayEnum>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(e) = q.get(ev.source) else { return };
    let cmd = match e {
        ArrayEnum::Mode => Mode::ALL.get(ev.value).map(|m| ArrayCmd::SetMode(*m)),
        ArrayEnum::Plane => Some(ArrayCmd::SetPlane(if ev.value == 1 {
            Plane::Xz
        } else {
            Plane::Xy
        })),
        ArrayEnum::By => By::ALL.get(ev.value).map(|b| ArrayCmd::SetBy(*b)),
    };
    if let Some(c) = cmd {
        out.write(StudioCommand::Array(c));
    }
}

fn on_toggle(
    ev: On<ValueChange<bool>>,
    q: Query<(), With<ArrayToggle>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if q.contains(ev.source) {
        out.write(StudioCommand::Array(ArrayCmd::ToggleNumbering));
    }
}

fn on_text(ev: On<NotesChanged>, q: Query<&ArrayText>, mut studio: ResMut<Studio>) {
    let Ok(t) = q.get(ev.entity) else { return };
    let text: String = ev.text.replace(['\n', '\r'], "");
    match t {
        ArrayText::Name => studio.array.name = text,
        ArrayText::Target => studio.array.number_target = text,
    }
}

/// Registers the panel.
pub fn plugin(app: &mut App) {
    app.add_observer(on_num)
        .add_observer(on_enum)
        .add_observer(on_toggle)
        .add_observer(on_text)
        .add_systems(Update, (sync_panel, update_summary).chain());
}
