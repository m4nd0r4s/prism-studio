//! The side panel of the UI editor and its controls (U2): one row per style prop (layout, size,
//! spacing, position, look) for the selected widget **or** for a class of a style sheet, with where
//! the value comes from (the widget's own, a class, the default) and a reset; the class picker; the
//! events with the controller's methods; the controller; the preview state and the sample data.
//!
//! A control is a kit field marked [`PropCtl`]; a global observer per kind of change turns it into a
//! [`UiCmd`] (`SetProp` for a widget, `StyleProp` for a class), so the same rows serve the panel and
//! the style editor.

use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::ColorChange;
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, EnumSpec, MenuChosen, MenuEntry, MenuItem, NotesChanged, NumberSpec, Tooltip,
    spawn_color_field, spawn_enum_field, spawn_notes_field, spawn_number_field, spawn_toggle_field,
};
use prism_scene::Value;
use prism_scene::ui::{self as sui, StyleSheet, WidgetKind};
use prism_studio_core::ui_edit::{
    self, Controller, Edges, Group, Origin, PROPS, PropSpec, PropTy, Side, Size, SizeMode,
};

use super::model::{EventField, PaletteItem, PreviewState, UiCmd};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;
use prism_studio_core::ui_edit::{AlignTo, Anchor, Sizing, Track};

/// What a prop control edits.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A widget of the document: its own value.
    Widget(String),
    /// A class of a style sheet.
    Class {
        /// The sheet's path.
        sheet: String,
        /// The class.
        class: String,
    },
}

/// Which part of a prop a control edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The mode of a length (auto, px, %, fr).
    Mode,
    /// The number of a length, or of a number prop.
    Num,
    /// One side of an edge prop.
    Edge(Side),
    /// A switch.
    Bool,
    /// A colour.
    Color,
    /// A part of grid track `i` of a `columns` or `rows` prop.
    Track(usize, TrackPart),
}

/// Which control of a grid track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackPart {
    /// px, %, fr, auto or minmax.
    Kind,
    /// The size (a minmax's smallest, in px).
    A,
    /// A minmax's largest.
    B,
}

/// A control of a style prop.
#[derive(Component, Clone, Debug)]
pub struct PropCtl {
    /// What it edits.
    pub target: Target,
    /// The prop (`padding`, `hover.background`).
    pub key: String,
    /// Which part of it.
    pub part: Part,
}

/// A button of a menu in the editor.
#[derive(Component, Clone, Debug, PartialEq)]
pub enum UiMenu {
    /// The resolution presets.
    Preset,
    /// What is behind the UI.
    Backdrop,
    /// The classes of the style sheets (adds one to this widget).
    AddClass(String),
    /// The behaviours of the project (the controller).
    Controller,
    /// The controller's methods (the event of a widget).
    Event(String, EventField),
}

/// The sample-data field.
#[derive(Component)]
pub struct SampleField;

/// Registers the observers of the panel's controls.
pub fn plugin(app: &mut App) {
    app.add_observer(on_num)
        .add_observer(on_enum)
        .add_observer(on_bool)
        .add_observer(on_color)
        .add_observer(on_menu_button)
        .add_observer(on_menu_chosen)
        .add_observer(on_notes);
}

// ---- reading ------------------------------------------------------------------------------------

/// The value of a prop as the widget (with its classes applied) or the class has it, in a style
/// sheet's form.
pub fn current(studio: &Studio, target: &Target, key: &str) -> Option<Value> {
    match target {
        Target::Widget(id) => {
            let scene = studio.scene.scene.as_ref()?;
            let refs = studio.ui.sheet_refs();
            let (styled, _) = ui_edit::styled(scene, &refs);
            ui_edit::read_prop(styled.get(id)?, key)
        }
        Target::Class { sheet, class } => {
            // the open document says what the sheet is now (saved or not)
            let text = studio.session()?.docs().get(sheet)?.text().to_string();
            let sh = StyleSheet::read(&text).ok()?;
            class_value(&sh, class, key)
        }
    }
}

/// The value of `key` of `class` (`hover.background` reads inside `hover`), tokens resolved.
pub fn class_value(sheet: &StyleSheet, class: &str, key: &str) -> Option<Value> {
    let props = sheet.props(class);
    match key.split_once('.') {
        Some((state, inner)) => {
            let v = props.iter().find(|(k, _)| k == state)?.1.clone();
            v.field(inner).cloned()
        }
        None => props.into_iter().find(|(k, _)| k == key).map(|(_, v)| v),
    }
}

fn size_of(v: &Option<Value>) -> Size {
    v.as_ref().and_then(Size::from_style).unwrap_or(Size::AUTO)
}

fn edges_of(v: &Option<Value>) -> Edges {
    v.as_ref()
        .and_then(Edges::from_style)
        .unwrap_or(Edges::all(0.0))
}

fn color_of(v: &Option<Value>) -> Option<[f32; 4]> {
    sui::color_of(v.as_ref()?)
}

// ---- rows ---------------------------------------------------------------------------------------

/// A section header.
pub fn header(c: &mut Commands, theme: &PrismTheme, parent: Entity, title: &str, id: &str) {
    let h = c
        .spawn((
            Node {
                margin: UiRect::top(Val::Px(8.0)),
                padding: UiRect::vertical(Val::Px(2.0)),
                ..default()
            },
            ui::tid(format!("studio.ui.section.{id}")),
            ChildOf(parent),
        ))
        .id();
    ui::label(
        c,
        theme,
        h,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        title.to_uppercase(),
    );
}

fn row_node(c: &mut Commands, parent: Entity, id: String) -> Entity {
    c.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            min_height: Val::Px(26.0),
            width: Val::Percent(100.0),
            ..default()
        },
        ui::tid(id),
        ChildOf(parent),
    ))
    .id()
}

fn caption(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: &str, width: f32) {
    let l = ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        text,
    );
    c.entity(l).insert(Node {
        width: Val::Px(width),
        flex_shrink: 0.0,
        ..default()
    });
}

fn ctl(target: &Target, key: &str, part: Part) -> PropCtl {
    PropCtl {
        target: target.clone(),
        key: key.to_string(),
        part,
    }
}

fn num_spec(unit: Option<&'static str>) -> NumberSpec {
    NumberSpec {
        step: Some(1.0),
        precision: 1,
        unit,
        pillar: Pillar::Tools,
        ..default()
    }
}

/// One row of a prop: label, the control for its type, where the value comes from and a reset.
#[allow(clippy::too_many_arguments)]
pub fn prop_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    target: &Target,
    spec: &PropSpec,
    value: Option<Value>,
    origin: Option<Origin>,
) {
    let key = spec.key;
    let row = row_node(c, parent, format!("studio.ui.prop.{key}"));
    caption(c, theme, row, spec.label, 78.0);
    let slot = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(2.0),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    match spec.ty {
        PropTy::Size => {
            let s = size_of(&value);
            let f = spawn_enum_field(
                c,
                theme,
                slot,
                format!("studio.ui.prop.{key}.mode"),
                EnumSpec::new(SizeMode::ALL.map(SizeMode::label)),
                SizeMode::ALL.iter().position(|m| *m == s.mode).unwrap_or(0),
            );
            c.entity(f).insert(ctl(target, key, Part::Mode));
            if s.mode != SizeMode::Auto {
                let f = spawn_number_field(
                    c,
                    theme,
                    slot,
                    format!("studio.ui.prop.{key}.num"),
                    num_spec(match s.mode {
                        SizeMode::Percent => Some("%"),
                        _ => None,
                    }),
                    s.n,
                );
                c.entity(f).insert(ctl(target, key, Part::Num));
            }
        }
        PropTy::Edges => {
            let e = edges_of(&value);
            for side in Side::ALL {
                let f = spawn_number_field(
                    c,
                    theme,
                    slot,
                    format!("studio.ui.prop.{key}.{}", side.field()),
                    NumberSpec {
                        min: Some(0.0),
                        ..num_spec(None)
                    },
                    e.side(side),
                );
                c.entity(f).insert((
                    ctl(target, key, Part::Edge(side)),
                    Tooltip::new(side.field().to_string()),
                    Node {
                        min_width: Val::Px(48.0),
                        width: Val::Px(52.0),
                        flex_grow: 0.0,
                        ..default()
                    },
                ));
            }
        }
        PropTy::Number { min, max, step } => {
            let f = spawn_number_field(
                c,
                theme,
                slot,
                format!("studio.ui.prop.{key}.num"),
                NumberSpec {
                    min: Some(min),
                    max: Some(max),
                    step: Some(step),
                    ..num_spec(None)
                },
                value.as_ref().and_then(Value::as_f64).unwrap_or(0.0) as f32,
            );
            c.entity(f).insert(ctl(target, key, Part::Num));
        }
        PropTy::Color => {
            let rgba = color_of(&value).unwrap_or([0.0, 0.0, 0.0, 0.0]);
            let lin = LinearRgba::from(Srgba::new(rgba[0], rgba[1], rgba[2], rgba[3]));
            let f = spawn_color_field(
                c,
                theme,
                slot,
                format!("studio.ui.prop.{key}.color"),
                lin,
                None,
            );
            c.entity(f).insert(ctl(target, key, Part::Color));
        }
        PropTy::Bool => {
            let on = matches!(value, Some(Value::Bool(true)));
            let f = spawn_toggle_field(
                c,
                theme,
                slot,
                format!("studio.ui.prop.{key}.bool"),
                on,
                None,
                Pillar::Tools,
            );
            c.entity(f).insert(ctl(target, key, Part::Bool));
        }
        PropTy::Choice(options) => {
            let now = value.as_ref().and_then(Value::as_str).unwrap_or("");
            for (label, _) in options {
                let cmd = set_cmd(target, key, Value::str(*label), None);
                let b = ui::button(
                    c,
                    theme,
                    slot,
                    format!("studio.ui.prop.{key}.{label}"),
                    &glyph(key, label),
                    None,
                    None,
                    if now == *label {
                        ButtonKind::Secondary
                    } else {
                        ButtonKind::Ghost
                    },
                    cmd,
                    true,
                );
                c.entity(b)
                    .insert(Tooltip::new(format!("{} {label}", spec.label)));
            }
        }
        PropTy::Text => {}
        PropTy::Tracks => {
            let tracks = value.as_ref().map(ui_edit::tracks_of).unwrap_or_default();
            for (i, t) in tracks.iter().enumerate() {
                track_controls(c, theme, slot, target, key, i, t, &tracks);
            }
            let mut more = tracks.clone();
            more.push(Track::fr(1.0));
            let b = ui::button(
                c,
                theme,
                slot,
                format!("studio.ui.prop.{key}.add"),
                "",
                Some(Icon::Plus),
                None,
                ButtonKind::Ghost,
                set_cmd(target, key, ui_edit::tracks_value(&more), None),
                true,
            );
            c.entity(b)
                .insert(Tooltip::new(format!("Add a 1fr track to {}", spec.label)));
        }
    }
    // where the value comes from, and the way back
    match origin {
        Some(Origin::Local) => {
            if let Target::Widget(id) = target {
                let b = ui::button(
                    c,
                    theme,
                    row,
                    format!("studio.ui.prop.{key}.reset"),
                    "",
                    Some(Icon::Reset),
                    None,
                    ButtonKind::Ghost,
                    StudioCommand::Ui(UiCmd::ResetProp {
                        id: id.clone(),
                        key: key.to_string(),
                    }),
                    true,
                );
                c.entity(b).insert(Tooltip::new(
                    "Reset: the class's value shows again".to_string(),
                ));
            }
            let t = ui::label(
                c,
                theme,
                row,
                TextRole::Caption,
                token::ACCENT_TOOLS,
                "local",
            );
            c.entity(t)
                .insert((ui::tid(format!("studio.ui.prop.{key}.origin")), inert()));
        }
        Some(Origin::Class(n)) => {
            let t = ui::label(
                c,
                theme,
                row,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!(".{n}"),
            );
            c.entity(t)
                .insert((ui::tid(format!("studio.ui.prop.{key}.origin")), inert()));
        }
        _ => {}
    }
}

/// The kinds a track control offers.
const TRACK_KINDS: [&str; 5] = ["px", "%", "fr", "auto", "min-max"];

/// Which of [`TRACK_KINDS`] a track is.
pub fn track_kind(t: &Track) -> usize {
    match (t.min, t.max) {
        (Sizing::Px(_), Sizing::Px(a)) if t.min == Sizing::Px(a) => 0,
        (Sizing::Percent(a), Sizing::Percent(b)) if a == b => 1,
        (Sizing::Auto, Sizing::Fr(_)) => 2,
        (Sizing::Auto, Sizing::Auto) => 3,
        _ => 4,
    }
}

/// The two numbers a track shows: its size (a minmax's smallest) and a minmax's largest.
pub fn track_nums(t: &Track) -> (f32, f32) {
    let n = |s: Sizing| match s {
        Sizing::Px(v) | Sizing::Percent(v) | Sizing::Fr(v) => v,
        _ => 0.0,
    };
    match track_kind(t) {
        4 => (n(t.min), n(t.max)),
        3 => (0.0, 0.0),
        _ => (n(t.max), 0.0),
    }
}

/// The track after one of its controls changed.
pub fn track_changed(t: &Track, part: TrackPart, change: TrackChange) -> Option<Track> {
    let (a, b) = track_nums(t);
    match (part, change) {
        (TrackPart::Kind, TrackChange::Choice(k)) => {
            let n = if a > 0.0 { a } else { 1.0 };
            Some(match k {
                0 => Track::px(if a > 0.0 { a } else { 100.0 }),
                1 => Track {
                    min: Sizing::Percent(n),
                    max: Sizing::Percent(n),
                },
                2 => Track::fr(n),
                3 => Track::AUTO,
                _ => Track::minmax(Sizing::Px(if a > 0.0 { a } else { 100.0 }), Sizing::Fr(1.0)),
            })
        }
        (TrackPart::A, TrackChange::Num(v)) => Some(match track_kind(t) {
            0 => Track::px(v.max(0.0)),
            1 => Track {
                min: Sizing::Percent(v.max(0.0)),
                max: Sizing::Percent(v.max(0.0)),
            },
            2 => Track::fr(v.max(0.0)),
            4 => Track::minmax(Sizing::Px(v.max(0.0)), t.max),
            _ => return None,
        }),
        (TrackPart::B, TrackChange::Num(v)) if track_kind(t) == 4 => Some(Track::minmax(
            t.min,
            match t.max {
                Sizing::Px(_) => Sizing::Px(v.max(0.0)),
                _ => Sizing::Fr(v.max(0.0)),
            },
        )),
        _ => {
            let _ = b;
            None
        }
    }
}

/// What changed in a track control.
#[derive(Clone, Copy, Debug)]
pub enum TrackChange {
    /// A kind was chosen.
    Choice(usize),
    /// A number was typed or dragged.
    Num(f32),
}

/// The controls of one grid track: its kind, its numbers and a button that takes it away.
#[allow(clippy::too_many_arguments)]
fn track_controls(
    c: &mut Commands,
    theme: &PrismTheme,
    slot: Entity,
    target: &Target,
    key: &str,
    i: usize,
    t: &Track,
    all: &[Track],
) {
    let chip = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                ..default()
            },
            ui::tid(format!("studio.ui.prop.{key}.track.{i}")),
            ChildOf(slot),
        ))
        .id();
    let kind = track_kind(t);
    let f = spawn_enum_field(
        c,
        theme,
        chip,
        format!("studio.ui.prop.{key}.track.{i}.kind"),
        EnumSpec::new(TRACK_KINDS),
        kind,
    );
    c.entity(f)
        .insert(ctl(target, key, Part::Track(i, TrackPart::Kind)));
    let (a, b) = track_nums(t);
    if kind != 3 {
        let f = spawn_number_field(
            c,
            theme,
            chip,
            format!("studio.ui.prop.{key}.track.{i}.a"),
            NumberSpec {
                min: Some(0.0),
                ..num_spec(None)
            },
            a,
        );
        c.entity(f).insert((
            ctl(target, key, Part::Track(i, TrackPart::A)),
            Node {
                min_width: Val::Px(44.0),
                width: Val::Px(52.0),
                flex_grow: 0.0,
                ..default()
            },
        ));
    }
    if kind == 4 {
        let f = spawn_number_field(
            c,
            theme,
            chip,
            format!("studio.ui.prop.{key}.track.{i}.b"),
            NumberSpec {
                min: Some(0.0),
                ..num_spec(Some(if matches!(t.max, Sizing::Px(_)) {
                    "px"
                } else {
                    "fr"
                }))
            },
            b,
        );
        c.entity(f).insert((
            ctl(target, key, Part::Track(i, TrackPart::B)),
            Node {
                min_width: Val::Px(44.0),
                width: Val::Px(56.0),
                flex_grow: 0.0,
                ..default()
            },
        ));
    }
    let mut rest = all.to_vec();
    rest.remove(i);
    let cmd = if rest.is_empty() {
        // the last track: no tracks is the prop taken away
        StudioCommand::Ui(match target {
            Target::Widget(id) => UiCmd::ResetProp {
                id: id.clone(),
                key: key.to_string(),
            },
            Target::Class { sheet, class } => UiCmd::StyleRemoveProp {
                sheet: sheet.clone(),
                class: class.clone(),
                prop: key.to_string(),
            },
        })
    } else {
        set_cmd(target, key, ui_edit::tracks_value(&rest), None)
    };
    let d = ui::button(
        c,
        theme,
        chip,
        format!("studio.ui.prop.{key}.track.{i}.remove"),
        "",
        Some(Icon::Close),
        None,
        ButtonKind::Ghost,
        cmd,
        true,
    );
    c.entity(d).insert(Tooltip::new("Take this track away"));
}

/// The 3x3 anchor pad and the stretch button: what the selected widgets are pinned to.
pub fn anchor_pad(c: &mut Commands, theme: &PrismTheme, parent: Entity, now: Option<Anchor>) {
    let row = row_node(c, parent, "studio.ui.anchor".into());
    caption(c, theme, row, "Anchor", 78.0);
    let pad = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    const GLYPHS: [&str; 9] = [
        "\u{2196}", "\u{2191}", "\u{2197}", "\u{2190}", "\u{25cf}", "\u{2192}", "\u{2199}",
        "\u{2193}", "\u{2198}",
    ];
    for r in 0..3 {
        let line = c
            .spawn((
                Node {
                    column_gap: Val::Px(2.0),
                    ..default()
                },
                ChildOf(pad),
            ))
            .id();
        for col in 0..3 {
            let a = Anchor::ALL[r * 3 + col];
            let b = ui::button(
                c,
                theme,
                line,
                format!("studio.ui.anchor.{}", a.id()),
                GLYPHS[r * 3 + col],
                None,
                None,
                if now == Some(a) {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Ghost
                },
                StudioCommand::Ui(UiCmd::Anchor(a)),
                true,
            );
            c.entity(b)
                .insert(Tooltip::new(format!("Pin to the {}", a.label())));
        }
    }
    let b = ui::button(
        c,
        theme,
        row,
        "studio.ui.anchor.stretch",
        "Stretch",
        None,
        None,
        if now == Some(Anchor::Stretch) {
            ButtonKind::Primary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Ui(UiCmd::Anchor(Anchor::Stretch)),
        true,
    );
    c.entity(b)
        .insert(Tooltip::new("Pin to all four sides (it fills its parent)"));
}

/// The align and distribute buttons, for a selection of several widgets.
pub fn align_bar(c: &mut Commands, theme: &PrismTheme, parent: Entity, count: usize) {
    let note = ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::ACCENT_TOOLS,
        format!("{count} widgets selected: a change applies to all of them"),
    );
    c.entity(note).insert(ui::tid("studio.ui.multi.note"));
    let row = c
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(2.0),
                row_gap: Val::Px(2.0),
                ..default()
            },
            ui::tid("studio.ui.align"),
            ChildOf(parent),
        ))
        .id();
    const GLYPH: [&str; 6] = ["L", "C", "R", "T", "M", "B"];
    for (i, to) in AlignTo::ALL.iter().enumerate() {
        let b = ui::button(
            c,
            theme,
            row,
            format!("studio.ui.align.{}", to.id()),
            GLYPH[i],
            None,
            None,
            ButtonKind::Ghost,
            StudioCommand::Ui(UiCmd::Align(*to)),
            true,
        );
        c.entity(b).insert(Tooltip::new(to.label().to_string()));
    }
    for (h, id, label, tip) in [
        (
            true,
            "distribute_h",
            "H",
            "Space evenly, left to right (three or more)",
        ),
        (
            false,
            "distribute_v",
            "V",
            "Space evenly, top to bottom (three or more)",
        ),
    ] {
        let b = ui::button(
            c,
            theme,
            row,
            format!("studio.ui.align.{id}"),
            label,
            None,
            None,
            ButtonKind::Ghost,
            StudioCommand::Ui(UiCmd::Distribute(h)),
            true,
        );
        c.entity(b).insert(Tooltip::new(tip.to_string()));
    }
}

fn glyph(key: &str, label: &str) -> String {
    match (key, label) {
        ("direction", "row") => "\u{2192}".into(),
        ("direction", "column") => "\u{2193}".into(),
        ("direction", "row_reverse") => "\u{2190}".into(),
        ("direction", "column_reverse") => "\u{2191}".into(),
        _ => label.to_string(),
    }
}

/// The command that sets a prop of a target.
pub fn set_cmd(target: &Target, key: &str, value: Value, gesture: Option<bool>) -> StudioCommand {
    StudioCommand::Ui(match target {
        Target::Widget(id) => UiCmd::SetProp {
            id: id.clone(),
            key: key.to_string(),
            value,
            gesture,
        },
        Target::Class { sheet, class } => UiCmd::StyleProp {
            sheet: sheet.clone(),
            class: class.clone(),
            prop: key.to_string(),
            value,
            gesture,
        },
    })
}

/// The rows of every group for the widget `id` of the document.
pub fn widget_rows(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    id: &str,
) {
    let Some(scene) = studio.scene.scene.as_ref() else {
        return;
    };
    let refs = studio.ui.sheet_refs();
    let (styled, _) = ui_edit::styled(scene, &refs);
    let Some(e) = styled.get(id) else { return };
    let kind = sui::kind_of(e);
    let target = Target::Widget(id.to_string());
    let selected = studio.scene.selection.len();
    if selected > 1 {
        align_bar(c, theme, parent, selected);
    }
    for g in Group::ALL {
        // a text widget has a font; a panel has none
        let rows: Vec<&PropSpec> = PROPS
            .iter()
            .filter(|p| p.group == g)
            .filter(|p| kind == WidgetKind::Text || !matches!(p.key, "font_size" | "text_align"))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let key = format!("group.{}", g.title());
        header(c, theme, parent, g.title(), &g.title().to_lowercase());
        if studio.ui.closed.contains(&key) {
            continue;
        }
        if g == Group::Position {
            anchor_pad(c, theme, parent, ui_edit::anchor_of(e));
        }
        for spec in rows {
            let v = ui_edit::read_prop(e, spec.key);
            let o = ui_edit::prop_origin(scene, &refs, id, spec.key);
            prop_row(c, theme, parent, &target, spec, v, Some(o));
        }
    }
}

// ---- classes, events, controller, preview ---------------------------------------------------------

fn menu_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    menu: UiMenu,
    id: String,
    label: &str,
    tip: &str,
) -> Entity {
    let b = ui::button(
        c,
        theme,
        parent,
        id,
        label,
        Some(Icon::ChevronDown),
        None,
        ButtonKind::Secondary,
        StudioCommand::Ui(UiCmd::Pan([0.0, 0.0])),
        true,
    );
    c.entity(b)
        .remove::<ui::StudioButton>()
        .insert((menu, Tooltip::new(tip.to_string())));
    b
}

/// The toolbar's menu buttons (the preset and the backdrop).
pub fn toolbar_menu(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    menu: UiMenu,
    id: &str,
    label: &str,
    tip: &str,
) -> Entity {
    menu_button(c, theme, parent, menu, id.to_string(), label, tip)
}

/// The classes of the widget, the picker, and the button to the sheets.
pub fn class_section(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    id: &str,
) {
    header(c, theme, parent, "Classes", "classes");
    let Some(e) = studio.scene.scene.as_ref().and_then(|s| s.get(id)) else {
        return;
    };
    let names = ui_edit::classes_of(e);
    let row = c
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
            ui::tid("studio.ui.classes"),
            ChildOf(parent),
        ))
        .id();
    for n in &names {
        let known = studio
            .ui
            .sheets
            .iter()
            .any(|s| s.sheet.classes.contains_key(n));
        let b = ui::button(
            c,
            theme,
            row,
            format!("studio.ui.class.{n}"),
            n,
            Some(Icon::Close),
            None,
            if known {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Ui(UiCmd::RemoveClass {
                id: id.to_string(),
                class: n.clone(),
            }),
            true,
        );
        c.entity(b).insert(Tooltip::new(if known {
            format!("Remove the class {n}")
        } else {
            format!("{n}: no style sheet has this class. Click to remove it")
        }));
    }
    menu_button(
        c,
        theme,
        row,
        UiMenu::AddClass(id.to_string()),
        "studio.ui.class.add".into(),
        "Add class",
        "Apply a class of the project's style sheets",
    );
    if let Some(sheet) = studio.ui.sheets.first() {
        let b = ui::button(
            c,
            theme,
            parent,
            "studio.ui.class.edit",
            "Edit style sheet",
            Some(Icon::Edit),
            None,
            ButtonKind::Ghost,
            StudioCommand::Ui(UiCmd::OpenStyle(sheet.rel.clone())),
            true,
        );
        c.entity(b).insert(Tooltip::new(sheet.rel.clone()));
    }
}

/// The controller of the document and the events of the widget.
pub fn controller_section(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    id: Option<&str>,
) {
    header(c, theme, parent, "Controller", "controller");
    let ctrl: &Controller = &studio.ui.controller;
    let row = row_node(c, parent, "studio.ui.controller".into());
    caption(c, theme, row, "Behaviour", 78.0);
    let label = ctrl.behaviour.clone().unwrap_or_else(|| "none".into());
    menu_button(
        c,
        theme,
        row,
        UiMenu::Controller,
        "studio.ui.controller.pick".into(),
        &label,
        "The behaviour on the root: its methods are what the events call",
    );
    if ctrl.missing {
        ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::STATUS_ERROR,
            format!(
                "{} is not a behaviour of the project's scripts",
                ctrl.behaviour.clone().unwrap_or_default()
            ),
        );
    }
    let Some(id) = id else { return };
    let Some(scene) = studio.scene.scene.as_ref() else {
        return;
    };
    let Some(info) = sui::widgets(scene).into_iter().find(|w| w.id == id) else {
        return;
    };
    let fields: &[EventField] = match info.kind {
        WidgetKind::Button => &[EventField::Click],
        WidgetKind::Toggle => &[EventField::Click, EventField::Change],
        WidgetKind::Slider | WidgetKind::TextInput | WidgetKind::List => &[EventField::Change],
        _ => &[],
    };
    for f in fields {
        let now = match f {
            EventField::Click => info.on_click.clone(),
            EventField::Change => info.on_change.clone(),
        };
        let row = row_node(c, parent, format!("studio.ui.event.{}", f.name()));
        caption(c, theme, row, f.name(), 78.0);
        menu_button(
            c,
            theme,
            row,
            UiMenu::Event(id.to_string(), *f),
            format!("studio.ui.event.{}.pick", f.name()),
            if now.is_empty() { "none" } else { &now },
            "A method of the controller",
        );
        if !now.is_empty()
            && ctrl.behaviour.is_some()
            && !ctrl.missing
            && let Err(why) = ui_edit::check_method(ctrl, &now)
        {
            let t = ui::label(
                c,
                theme,
                parent,
                TextRole::Caption,
                token::STATUS_ERROR,
                why,
            );
            c.entity(t)
                .insert(ui::tid(format!("studio.ui.event.{}.error", f.name())));
            ui::button(
                c,
                theme,
                parent,
                format!("studio.ui.event.{}.create", f.name()),
                &format!("Create method {now}"),
                Some(Icon::Plus),
                None,
                ButtonKind::Secondary,
                StudioCommand::Ui(UiCmd::CreateMethod(now.clone())),
                true,
            );
        }
    }
}

/// The preview state and the sample data.
pub fn preview_section(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    header(c, theme, parent, "Preview", "preview");
    let row = row_node(c, parent, "studio.ui.states".into());
    caption(c, theme, row, "State", 78.0);
    let box_ = c
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(2.0),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    for s in [
        PreviewState::None,
        PreviewState::Hover,
        PreviewState::Pressed,
        PreviewState::Disabled,
    ] {
        ui::button(
            c,
            theme,
            box_,
            format!("studio.ui.state.{}", s.name()),
            s.name(),
            None,
            None,
            if studio.ui.preview == s {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Ui(UiCmd::State(s)),
            true,
        );
    }
    let row = row_node(c, parent, "studio.ui.sample".into());
    caption(c, theme, row, "Sample", 78.0);
    let f = spawn_notes_field(
        c,
        theme,
        row,
        "studio.ui.sample.field",
        &studio.ui.sample_text,
        1.0,
    );
    c.entity(f).insert(SampleField);
    let vars = studio
        .scene
        .scene
        .as_ref()
        .map(ui_edit::binding_vars)
        .unwrap_or_default();
    if !vars.is_empty() {
        let names: Vec<String> = vars.iter().map(|(n, _)| n.clone()).collect();
        ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("bindings: {}", names.join(", ")),
        );
    }
}

// ---- observers ----------------------------------------------------------------------------------

/// The state blocks of a class (`hover: ( background: .. )`) as props of the style editor.
pub const STATE_PROPS: [PropSpec; 6] = [
    PropSpec {
        key: "hover.background",
        label: "Hover bg",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "hover.color",
        label: "Hover text",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "pressed.background",
        label: "Pressed bg",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "pressed.color",
        label: "Pressed text",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "disabled.background",
        label: "Disabled bg",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "disabled.color",
        label: "Disabled text",
        group: Group::Look,
        ty: PropTy::Color,
    },
];

/// The spec of a prop of the panel or of a class's state block.
pub fn spec_of(key: &str) -> Option<&'static PropSpec> {
    ui_edit::prop_spec(key).or_else(|| STATE_PROPS.iter().find(|p| p.key == key))
}

/// What a control changed.
enum Change {
    Num(f32),
    Choice(usize),
    Bool(bool),
    Color(Srgba),
}

fn command_for(
    studio: &Studio,
    c: &PropCtl,
    change: Change,
    gesture: Option<bool>,
) -> Option<StudioCommand> {
    let spec = spec_of(&c.key)?;
    let cur = current(studio, &c.target, &c.key);
    if let (PropTy::Tracks, Part::Track(i, part)) = (spec.ty, c.part) {
        let mut tracks = cur.as_ref().map(ui_edit::tracks_of).unwrap_or_default();
        let ch = match change {
            Change::Num(v) => TrackChange::Num(v),
            Change::Choice(k) => TrackChange::Choice(k),
            _ => return None,
        };
        let t = tracks.get(i)?;
        tracks[i] = track_changed(t, part, ch)?;
        return Some(set_cmd(
            &c.target,
            &c.key,
            ui_edit::tracks_value(&tracks),
            gesture,
        ));
    }
    let value = match (spec.ty, c.part, change) {
        (PropTy::Size, Part::Mode, Change::Choice(i)) => {
            let old = size_of(&cur);
            let mode = *SizeMode::ALL.get(i)?;
            if mode == SizeMode::Fr {
                return Some(set_cmd(
                    &c.target,
                    "grow",
                    Value::Float(old.n.max(1.0) as f64),
                    gesture,
                ));
            }
            let n = if old.n == 0.0 && mode != SizeMode::Auto {
                100.0
            } else {
                old.n
            };
            Size { mode, n }.to_style()
        }
        (PropTy::Size, Part::Num, Change::Num(v)) => {
            let old = size_of(&cur);
            let mode = if old.mode == SizeMode::Auto {
                SizeMode::Px
            } else {
                old.mode
            };
            Size { mode, n: v }.to_style()
        }
        (PropTy::Edges, Part::Edge(side), Change::Num(v)) => {
            let e = edges_of(&cur).with(side, v.max(0.0));
            return Some(match &c.target {
                Target::Widget(id) => StudioCommand::Ui(UiCmd::Edge {
                    id: id.clone(),
                    key: c.key.clone(),
                    edges: e,
                    gesture,
                }),
                t => set_cmd(t, &c.key, e.to_style(), gesture),
            });
        }
        (PropTy::Number { .. }, _, Change::Num(v)) => Value::Float(v as f64),
        (PropTy::Bool, _, Change::Bool(b)) => Value::Bool(b),
        (PropTy::Choice(t), _, Change::Choice(i)) => Value::str(t.get(i)?.0),
        (PropTy::Color, _, Change::Color(rgba)) => Value::str(ui_edit::hex_of([
            rgba.red, rgba.green, rgba.blue, rgba.alpha,
        ])),
        _ => return None,
    };
    Some(set_cmd(&c.target, &c.key, value, gesture))
}

fn on_num(
    ev: On<ValueChange<f32>>,
    ctls: Query<&PropCtl>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(c) = ctls.get(ev.source) else { return };
    if let Some(cmd) = command_for(&studio, c, Change::Num(ev.value), Some(ev.is_final)) {
        out.write(cmd);
    }
}

fn on_enum(
    ev: On<ValueChange<usize>>,
    ctls: Query<&PropCtl>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(c) = ctls.get(ev.source) else { return };
    if let Some(cmd) = command_for(&studio, c, Change::Choice(ev.value), None) {
        out.write(cmd);
    }
}

fn on_bool(
    ev: On<ValueChange<bool>>,
    ctls: Query<&PropCtl>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(c) = ctls.get(ev.source) else { return };
    if let Some(cmd) = command_for(&studio, c, Change::Bool(ev.value), None) {
        out.write(cmd);
    }
}

fn on_color(
    ev: On<ColorChange>,
    ctls: Query<&PropCtl>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(c) = ctls.get(ev.entity) else { return };
    let rgba: Srgba = Srgba::from(ev.value);
    if let Some(cmd) = command_for(&studio, c, Change::Color(rgba), Some(ev.is_final)) {
        out.write(cmd);
    }
}

fn on_notes(
    ev: On<NotesChanged>,
    sample: Query<(), With<SampleField>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if sample.contains(ev.entity) {
        out.write(StudioCommand::Ui(UiCmd::Sample(ev.text.clone())));
    }
}

/// The items of a menu.
pub fn menu_items(menu: &UiMenu, studio: &Studio) -> Vec<MenuItem> {
    let entry = |id: String, label: String, on: bool| -> MenuItem {
        let e = MenuEntry::new(id, label);
        if on { e.icon(Icon::Check) } else { e }.into()
    };
    match menu {
        UiMenu::Preset => {
            let c = studio.ui.canvas;
            ui_edit::PRESETS
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    entry(
                        format!("preset:{i}"),
                        p.name.to_string(),
                        p.w == c.w && p.h == c.h,
                    )
                })
                .collect()
        }
        UiMenu::Backdrop => [
            (ui_edit::Backdrop::Game, "Game"),
            (ui_edit::Backdrop::Checker, "Checker"),
            (ui_edit::Backdrop::Light, "Light"),
        ]
        .into_iter()
        .map(|(b, n)| {
            entry(
                format!("backdrop:{n}"),
                n.to_string(),
                studio.ui.backdrop == b,
            )
        })
        .collect(),
        UiMenu::AddClass(id) => {
            let have: Vec<String> = studio
                .scene
                .scene
                .as_ref()
                .and_then(|s| s.get(id))
                .map(ui_edit::classes_of)
                .unwrap_or_default();
            let mut v = Vec::new();
            for sh in &studio.ui.sheets {
                for n in sh.sheet.class_names() {
                    if !have.iter().any(|h| h == n) {
                        v.push(entry(format!("class:{n}"), n.to_string(), false));
                    }
                }
            }
            if v.is_empty() {
                v.push(MenuEntry::new("none", "No class left to add").into());
            }
            v
        }
        UiMenu::Controller => {
            let now = studio.ui.controller.behaviour.clone().unwrap_or_default();
            let mut v = vec![entry("ctrl:".into(), "none".into(), now.is_empty())];
            for b in &studio.scripts.table.behaviours {
                v.push(entry(
                    format!("ctrl:{}", b.name),
                    b.name.clone(),
                    b.name == now,
                ));
            }
            v
        }
        UiMenu::Event(id, field) => {
            let info = studio
                .scene
                .scene
                .as_ref()
                .and_then(|s| sui::widgets(s).into_iter().find(|w| w.id == *id));
            let now = info
                .map(|i| match field {
                    EventField::Click => i.on_click,
                    EventField::Change => i.on_change,
                })
                .unwrap_or_default();
            let mut v = vec![entry("method:".into(), "none".into(), now.is_empty())];
            for m in &studio.ui.controller.methods {
                v.push(entry(
                    format!("method:{}", m.name),
                    m.name.clone(),
                    m.name == now,
                ));
            }
            let suggest = match field {
                EventField::Click => format!("{id}_clicked"),
                EventField::Change => format!("{id}_changed"),
            };
            if studio.ui.controller.behaviour.is_some()
                && !studio.ui.controller.missing
                && !studio
                    .ui
                    .controller
                    .methods
                    .iter()
                    .any(|m| m.name == suggest)
            {
                v.push(MenuItem::Separator);
                v.push(
                    MenuEntry::new(format!("new:{suggest}"), format!("New method {suggest}"))
                        .icon(Icon::Plus)
                        .into(),
                );
            }
            v
        }
    }
}

/// What a choice in a menu does.
pub fn menu_commands(menu: &UiMenu, id: &str) -> Vec<UiCmd> {
    match menu {
        UiMenu::Preset => id
            .strip_prefix("preset:")
            .and_then(|n| n.parse().ok())
            .map(UiCmd::Preset)
            .into_iter()
            .collect(),
        UiMenu::Backdrop => match id.strip_prefix("backdrop:") {
            Some("Game") => vec![UiCmd::Backdrop(ui_edit::Backdrop::Game)],
            Some("Checker") => vec![UiCmd::Backdrop(ui_edit::Backdrop::Checker)],
            Some("Light") => vec![UiCmd::Backdrop(ui_edit::Backdrop::Light)],
            _ => Vec::new(),
        },
        UiMenu::AddClass(w) => id
            .strip_prefix("class:")
            .map(|n| UiCmd::AddClass {
                id: w.clone(),
                class: n.to_string(),
            })
            .into_iter()
            .collect(),
        UiMenu::Controller => id
            .strip_prefix("ctrl:")
            .map(|n| UiCmd::SetController(n.to_string()))
            .into_iter()
            .collect(),
        UiMenu::Event(w, field) => {
            if let Some(m) = id.strip_prefix("method:") {
                vec![UiCmd::SetEvent {
                    id: w.clone(),
                    field: *field,
                    method: m.to_string(),
                }]
            } else if let Some(m) = id.strip_prefix("new:") {
                vec![
                    UiCmd::SetEvent {
                        id: w.clone(),
                        field: *field,
                        method: m.to_string(),
                    },
                    UiCmd::CreateMethod(m.to_string()),
                ]
            } else {
                Vec::new()
            }
        }
    }
}

fn on_menu_button(
    ev: On<bevy::ui_widgets::Activate>,
    buttons: Query<&UiMenu>,
    mut commands: Commands,
) {
    let Ok(menu) = buttons.get(ev.entity) else {
        return;
    };
    let (menu, target) = (menu.clone(), ev.entity);
    commands.queue(move |w: &mut World| {
        let items = menu_items(&menu, w.resource::<Studio>());
        crate::details_ui::open_below(w, target, items, false);
    });
}

fn on_menu_chosen(
    ev: On<MenuChosen>,
    buttons: Query<&UiMenu>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(menu) = buttons.get(ev.entity) else {
        return;
    };
    for cmd in menu_commands(menu, &ev.id) {
        out.write(StudioCommand::Ui(cmd));
    }
}

/// A palette item as a button label.
pub fn item_label(item: &PaletteItem) -> String {
    item.label()
}
