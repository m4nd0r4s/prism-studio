//! The style editor (U2): a `.style.ron` as tokens and classes.
//!
//! ```text
//! ┌ tokens ───────────────┬ classes ──────────┬ the class's props ─────────────────────────┐
//! │ bg      [■ #0a0b18] ✕ │ ▸ panel           │ Layout  Display [flex][grid] …             │
//! │ accent  [■ #a78bfa] ✕ │   button  ◂       │ Look    Background [■]  ✕ (set by the class)│
//! │ gap     [ 8.0 ]     ✕ │   title           │         Hover bg  [■]                       │
//! │ [new token] [+]       │ [new class] [+]   │                                            │
//! └───────────────────────┴───────────────────┴────────────────────────────────────────────┘
//! ```
//!
//! Every control is one line-surgical edit of the sheet's text (`ui_edit::edit_token`,
//! `edit_class`), so a change touches that line and nothing else, and it is one undo step (a scrub
//! is one step).

use bevy::prelude::*;
use bevy::ui_widgets::{Activate, ValueChange};
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::ColorChange;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, NotesChanged, NumberSpec, Tooltip, spawn_color_field, spawn_notes_field,
    spawn_number_field,
};
use prism_scene::Value;
use prism_scene::ui::{StyleSheet, color_of};
use prism_studio_core::ui_edit::{self, Group, Origin, PROPS, PropSpec};

use super::model::UiCmd;
use super::panel::{self, STATE_PROPS, Target};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// A control of a token.
#[derive(Component, Clone, Debug)]
pub struct TokenCtl {
    /// The sheet.
    pub sheet: String,
    /// The token.
    pub name: String,
}

/// The field a new name is typed in.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewName {
    /// A class.
    Class,
    /// A token.
    Token,
}

/// The button that adds what a [`NewName`] field says.
#[derive(Component, Clone, Debug)]
pub struct AddButton {
    /// The sheet.
    pub sheet: String,
    /// What it adds.
    pub kind: NewName,
}

/// Registers the style editor's observers.
pub fn plugin(app: &mut App) {
    app.add_observer(on_token_num)
        .add_observer(on_token_color)
        .add_observer(on_new_name)
        .add_observer(on_add);
}

fn on_token_num(
    ev: On<ValueChange<f32>>,
    tokens: Query<&TokenCtl>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(t) = tokens.get(ev.source) else { return };
    out.write(StudioCommand::Ui(UiCmd::StyleToken {
        sheet: t.sheet.clone(),
        name: t.name.clone(),
        value: Value::Float(ev.value as f64),
    }));
}

fn on_token_color(
    ev: On<ColorChange>,
    tokens: Query<&TokenCtl>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(t) = tokens.get(ev.entity) else { return };
    let c = Srgba::from(ev.value);
    out.write(StudioCommand::Ui(UiCmd::StyleToken {
        sheet: t.sheet.clone(),
        name: t.name.clone(),
        value: Value::str(ui_edit::hex_of([c.red, c.green, c.blue, c.alpha])),
    }));
}

fn on_new_name(ev: On<NotesChanged>, fields: Query<&NewName>, mut studio: ResMut<Studio>) {
    if let Ok(kind) = fields.get(ev.entity) {
        let slot = match kind {
            NewName::Class => &mut studio.ui.class_text,
            NewName::Token => &mut studio.ui.method_text,
        };
        *slot = ev.text.trim().to_string();
    }
}

fn on_add(
    ev: On<Activate>,
    buttons: Query<&AddButton>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(b) = buttons.get(ev.entity) else {
        return;
    };
    match b.kind {
        NewName::Class => {
            let name = studio.ui.class_text.clone();
            if !name.is_empty() {
                out.write(StudioCommand::Ui(UiCmd::StyleAddClass {
                    sheet: b.sheet.clone(),
                    class: name.clone(),
                }));
                out.write(StudioCommand::Ui(UiCmd::SelectClass(Some(name))));
            }
        }
        NewName::Token => {
            let name = studio.ui.method_text.clone();
            if !name.is_empty() {
                out.write(StudioCommand::Ui(UiCmd::StyleToken {
                    sheet: b.sheet.clone(),
                    name,
                    value: Value::str("#ffffff"),
                }));
            }
        }
    }
}

fn column(c: &mut Commands, parent: Entity, width: Option<f32>, id: &str) -> Entity {
    c.spawn((
        Node {
            width: width.map_or(Val::Auto, Val::Px),
            flex_grow: if width.is_some() { 0.0 } else { 1.0 },
            flex_shrink: 1.0,
            flex_basis: if width.is_some() {
                Val::Auto
            } else {
                Val::Px(0.0)
            },
            min_width: Val::Px(if width.is_some() { 180.0 } else { 240.0 }),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(10.0)),
            row_gap: Val::Px(3.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        bevy::ui_widgets::ScrollArea,
        ui::tid(id.to_string()),
        ChildOf(parent),
    ))
    .id()
}

/// Builds the style editor of the active style sheet into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(rel) = studio
        .session()
        .and_then(|s| s.docs().active_doc())
        .map(|d| d.rel().to_string())
    else {
        return;
    };
    let text = studio
        .session()
        .and_then(|s| s.docs().get(&rel))
        .map(|d| d.text().to_string())
        .unwrap_or_default();
    let host = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_BASE)),
            ui::tid("studio.style"),
            ChildOf(parent),
        ))
        .id();
    let sheet = match StyleSheet::read(&text) {
        Ok(s) => s,
        Err(e) => {
            let body = column(c, host, None, "studio.style.error");
            ui::label(
                c,
                theme,
                body,
                TextRole::Body,
                token::STATUS_ERROR,
                format!("This style sheet does not read: {e}"),
            );
            ui::label(
                c,
                theme,
                body,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "Fix it in the Text view; the editor comes back when it reads.",
            );
            return;
        }
    };
    tokens_column(c, theme, host, &rel, &sheet);
    classes_column(c, theme, host, studio, &rel, &sheet);
    props_column(c, theme, host, studio, &rel, &sheet);
}

fn new_name_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    rel: &str,
    kind: NewName,
    id: &str,
    hint: &str,
) {
    let row = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let f = spawn_notes_field(c, theme, row, format!("{id}.name"), "", 1.0);
    c.entity(f).insert(kind);
    let b = ui::button(
        c,
        theme,
        row,
        format!("{id}.add"),
        "",
        Some(Icon::Plus),
        None,
        ButtonKind::Secondary,
        StudioCommand::Ui(UiCmd::Pan([0.0, 0.0])),
        true,
    );
    c.entity(b).remove::<ui::StudioButton>().insert((
        AddButton {
            sheet: rel.to_string(),
            kind,
        },
        Tooltip::new(hint.to_string()),
    ));
}

fn tokens_column(
    c: &mut Commands,
    theme: &PrismTheme,
    host: Entity,
    rel: &str,
    sheet: &StyleSheet,
) {
    let col = column(c, host, Some(280.0), "studio.style.tokens");
    panel::header(c, theme, col, "Tokens", "tokens");
    for (name, value) in &sheet.tokens {
        let row = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    min_height: Val::Px(26.0),
                    ..default()
                },
                ui::tid(format!("studio.style.token.{name}")),
                ChildOf(col),
            ))
            .id();
        let l = ui::label(
            c,
            theme,
            row,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            name.clone(),
        );
        c.entity(l).insert(Node {
            width: Val::Px(70.0),
            flex_shrink: 0.0,
            ..default()
        });
        let ctl = TokenCtl {
            sheet: rel.to_string(),
            name: name.clone(),
        };
        // a token that is a colour is a colour field; a number is a number field
        match (sheet.token(name).and_then(color_of), value.as_f64()) {
            (_, Some(n)) => {
                let f = spawn_number_field(
                    c,
                    theme,
                    row,
                    format!("studio.style.token.{name}.num"),
                    NumberSpec {
                        step: Some(1.0),
                        precision: 1,
                        pillar: Pillar::Tools,
                        ..default()
                    },
                    n as f32,
                );
                c.entity(f).insert(ctl);
            }
            (Some(rgba), _) => {
                let lin = LinearRgba::from(Srgba::new(rgba[0], rgba[1], rgba[2], rgba[3]));
                let f = spawn_color_field(
                    c,
                    theme,
                    row,
                    format!("studio.style.token.{name}.color"),
                    lin,
                    None,
                );
                c.entity(f).insert(ctl);
            }
            _ => {
                ui::label(
                    c,
                    theme,
                    row,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    value.to_ron(),
                );
            }
        }
        let b = ui::button(
            c,
            theme,
            row,
            format!("studio.style.token.{name}.remove"),
            "",
            Some(Icon::Close),
            None,
            ButtonKind::Ghost,
            StudioCommand::Ui(UiCmd::StyleRemoveToken {
                sheet: rel.to_string(),
                name: name.clone(),
            }),
            true,
        );
        c.entity(b)
            .insert(Tooltip::new(format!("Remove the token {name}")));
    }
    new_name_row(
        c,
        theme,
        col,
        rel,
        NewName::Token,
        "studio.style.token.new",
        "Add a token (a colour, white to start)",
    );
}

fn classes_column(
    c: &mut Commands,
    theme: &PrismTheme,
    host: Entity,
    studio: &Studio,
    rel: &str,
    sheet: &StyleSheet,
) {
    let col = column(c, host, Some(220.0), "studio.style.classes");
    panel::header(c, theme, col, "Classes", "classes");
    let selected = studio.ui.style_class.clone();
    for name in sheet.class_names() {
        let row = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    ..default()
                },
                ChildOf(col),
            ))
            .id();
        ui::button(
            c,
            theme,
            row,
            format!("studio.style.class.{name}"),
            name,
            None,
            None,
            if selected.as_deref() == Some(name) {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Ui(UiCmd::SelectClass(Some(name.to_string()))),
            true,
        );
        let b = ui::button(
            c,
            theme,
            row,
            format!("studio.style.class.{name}.remove"),
            "",
            Some(Icon::Close),
            None,
            ButtonKind::Ghost,
            StudioCommand::Ui(UiCmd::StyleRemoveClass {
                sheet: rel.to_string(),
                class: name.to_string(),
            }),
            true,
        );
        c.entity(b)
            .insert(Tooltip::new(format!("Remove the class {name}")));
    }
    new_name_row(
        c,
        theme,
        col,
        rel,
        NewName::Class,
        "studio.style.class.new",
        "Add an empty class",
    );
}

fn props_column(
    c: &mut Commands,
    theme: &PrismTheme,
    host: Entity,
    studio: &Studio,
    rel: &str,
    sheet: &StyleSheet,
) {
    let col = column(c, host, None, "studio.style.props");
    let Some(class) = studio
        .ui
        .style_class
        .clone()
        .filter(|n| sheet.classes.contains_key(n))
        .or_else(|| sheet.class_names().first().map(|s| s.to_string()))
    else {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Add a class to edit its props",
        );
        return;
    };
    let t = ui::label(
        c,
        theme,
        col,
        TextRole::Body,
        token::TEXT_PRIMARY,
        format!(".{class}"),
    );
    c.entity(t).insert(ui::tid("studio.style.props.title"));
    let target = Target::Class {
        sheet: rel.to_string(),
        class: class.clone(),
    };
    let own_props = sheet.classes.get(&class).cloned().unwrap_or_default();
    let row_for = |c: &mut Commands, spec: &PropSpec| {
        let key = spec.key;
        let (state, inner) = key.split_once('.').unwrap_or(("", key));
        // the class sets it itself (not through `extends`): the value has a way back
        let own = if state.is_empty() {
            own_props.iter().any(|(k, _)| k == key)
        } else {
            own_props
                .iter()
                .find(|(k, _)| k == state)
                .is_some_and(|(_, v)| v.field(inner).is_some())
        };
        let v = panel::class_value(sheet, &class, key);
        panel::prop_row(
            c,
            theme,
            col,
            &target,
            spec,
            v,
            Some(if own { Origin::Local } else { Origin::Default }),
        );
        if own {
            let b = ui::button(
                c,
                theme,
                col,
                format!("studio.style.prop.{key}.remove"),
                "",
                Some(Icon::Trash),
                None,
                ButtonKind::Ghost,
                StudioCommand::Ui(UiCmd::StyleRemoveProp {
                    sheet: rel.to_string(),
                    class: class.clone(),
                    prop: key.to_string(),
                }),
                true,
            );
            c.entity(b)
                .insert(Tooltip::new(format!("Remove {key} from the class")));
        }
    };
    for g in Group::ALL {
        panel::header(c, theme, col, g.title(), &g.title().to_lowercase());
        for spec in PROPS.iter().filter(|p| p.group == g) {
            row_for(c, spec);
        }
        if g == Group::Look {
            for spec in &STATE_PROPS {
                row_for(c, spec);
            }
        }
    }
}
