//! The document view of a data asset (S9): its type, its parent and the chain, its fields with
//! their source tags (*Overridden*: this file sets it; *Inherited*: an ancestor does; *Default*:
//! the type's own), what is wrong with it, and where it is used.
//!
//! The field rows are Details' own ([`details_ui::component_rows`]) fed with the chain's layers, so
//! a number, a colour, an enum or an asset handle is the control it is on an entity, with the same
//! reset arrow. Each control writes one line of the document ([`DataCmd`]); a parent is chosen from
//! a menu of the project's data assets of the same type.

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, MenuEntry, MenuItem, Tooltip};
use prism_scene::schema::{ComponentInfo, data_types};
use prism_studio_core::check::Severity;

use crate::browser::AssetCmd;
use crate::commands::StudioCommand;
use crate::data_model::{DataCmd, DataView};
use crate::details_ui::{self, Cx, DATA_ID, MenuButton};
use crate::model::Studio;
use crate::ui;

/// The id of an entry of the parent menu that takes the parent away.
pub const NO_PARENT: &str = "-";

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A one-line link that opens an asset (a parent, a child, a user).
fn link(c: &mut Commands, theme: &PrismTheme, parent: Entity, id: String, path: &str, note: &str) {
    let row = ui::clickable_row(
        c,
        theme,
        parent,
        Node {
            height: Val::Px(theme.metrics().row),
            padding: UiRect::axes(Val::Px(6.0), Val::Px(0.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            flex_shrink: 0.0,
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
        StudioCommand::Assets(AssetCmd::Open(path.to_string())),
    );
    c.entity(row)
        .insert((ui::tid(id), Tooltip::new(format!("Open {path}"))));
    ui::icon(c, theme, row, Icon::File, 12.0, token::TEXT_SECONDARY);
    ui::label(
        c,
        theme,
        row,
        TextRole::Small,
        token::TEXT_PRIMARY,
        name_of(path),
    );
    ui::label(
        c,
        theme,
        row,
        TextRole::MonoSmall,
        token::TEXT_TERTIARY,
        path,
    );
    if !note.is_empty() {
        ui::label(c, theme, row, TextRole::Caption, token::TEXT_TERTIARY, note);
    }
}

fn heading(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: String, id: &str) {
    let row = ui::hbox(c, parent, 6.0);
    c.entity(row).insert((
        Node {
            height: Val::Px(theme.metrics().row + 4.0),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            flex_shrink: 0.0,
            border: UiRect::top(Val::Px(1.0)),
            margin: UiRect::top(Val::Px(8.0)),
            ..default()
        },
        BorderColor::all(theme.color(token::BORDER_SUBTLE)),
        ui::tid(id.to_string()),
    ));
    ui::label(
        c,
        theme,
        row,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        text,
    );
}

/// Builds the view of a data asset into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &DataView) {
    let scroll = ui::scroll_area(c, parent);
    c.entity(scroll).insert(ui::tid("studio.data"));
    let col = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                width: Val::Percent(100.0),
                max_width: Val::Px(820.0),
                flex_shrink: 0.0,
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                ..default()
            },
            ChildOf(scroll),
        ))
        .id();
    // The title: the type, and which asset this is.
    let title = ui::hbox(c, col, 8.0);
    ui::icon(c, theme, title, Icon::Sliders, 16.0, token::ACCENT_TOOLS);
    let ty = v.ty.as_deref().unwrap_or("no type");
    let t = ui::label(c, theme, title, TextRole::Title, token::TEXT_PRIMARY, ty);
    c.entity(t).insert(ui::tid("studio.data.type"));
    ui::label(
        c,
        theme,
        title,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "data asset",
    );
    ui::label(
        c,
        theme,
        col,
        TextRole::MonoSmall,
        token::TEXT_TERTIARY,
        &v.asset,
    );
    if let Some(why) = &v.invalid {
        let row = ui::hbox(c, col, 6.0);
        ui::icon(c, theme, row, Icon::Error, 12.0, token::STATUS_ERROR);
        let l = ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::STATUS_ERROR,
            format!("This file does not read as a data asset: {why}"),
        );
        c.entity(l).insert(ui::tid("studio.data.invalid"));
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Nothing is lost: the Text view shows the file and fixes it.",
        );
        problems(c, theme, col, v);
        return;
    }
    if !v.known && v.ty.is_some() {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "This Studio does not know the type (the game defines it): the values are shown as written.",
        );
    }
    // The parent and the chain.
    inheritance(c, theme, col, v);
    // The actions.
    let actions = ui::hbox(c, col, 6.0);
    let child = ui::button(
        c,
        theme,
        actions,
        "studio.data.new_child",
        "New child",
        Some(Icon::Plus),
        None,
        ButtonKind::Secondary,
        StudioCommand::Assets(AssetCmd::NewDataChild(v.asset.clone())),
        v.ty.is_some(),
    );
    c.entity(child).insert(Tooltip::new(
        "A new data asset that inherits from this one and sets nothing yet",
    ));
    let revert = ui::button(
        c,
        theme,
        actions,
        "studio.data.revert_all",
        &format!("Revert all ({})", v.sets),
        Some(Icon::Reset),
        None,
        ButtonKind::Ghost,
        StudioCommand::Data(DataCmd::RevertAll),
        v.sets > 0 && !v.read_only,
    );
    c.entity(revert).insert(Tooltip::new(
        "Take every value this file sets back to what the parent (or the type) says",
    ));
    problems(c, theme, col, v);
    // The fields.
    if let Some(comp) = &v.comp {
        let shown = if v.parent.is_some() {
            format!("{} \u{b7} {} set here", comp.short, v.sets)
        } else {
            format!("{} \u{b7} {} set", comp.short, v.sets)
        };
        heading(c, theme, col, shown, "studio.data.values");
        let body = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    width: Val::Percent(100.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(col),
            ))
            .id();
        let cx = Cx {
            id: DATA_ID.to_string(),
            comp: comp.key.clone(),
            short: comp.short.clone(),
            layers: comp.layers.clone(),
            instance: true,
            param: None,
            sealed: Vec::new(),
            others: Vec::new(),
        };
        details_ui::component_rows(c, theme, body, &cx, comp);
    }
    where_used(c, theme, col, v);
}

fn inheritance(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &DataView) {
    let row = ui::hbox(c, col, 8.0);
    // The buttons wrap under the name in a narrow panel instead of running out of it.
    c.entity(row).insert(Node {
        min_height: Val::Px(theme.metrics().row + 6.0),
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(8.0),
        row_gap: Val::Px(2.0),
        flex_shrink: 0.0,
        ..default()
    });
    ui::label(
        c,
        theme,
        row,
        TextRole::SmallStrong,
        token::TEXT_SECONDARY,
        "Inherits from",
    );
    match &v.parent {
        Some(p) => {
            let l = ui::label(c, theme, row, TextRole::Small, token::ACCENT_TOOLS, p);
            c.entity(l).insert(ui::tid("studio.data.parent"));
        }
        None => {
            let l = ui::label(
                c,
                theme,
                row,
                TextRole::Small,
                token::TEXT_TERTIARY,
                "nothing (this is a base)",
            );
            c.entity(l).insert(ui::tid("studio.data.parent"));
        }
    }
    let change = ui::button(
        c,
        theme,
        row,
        "studio.data.parent_menu",
        if v.parent.is_some() {
            "Change\u{2026}"
        } else {
            "Set parent\u{2026}"
        },
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Data(DataCmd::RevertAll),
        !v.read_only,
    );
    // The button opens the menu below it; it does not send the placeholder command.
    c.entity(change)
        .remove::<crate::ui::StudioButton>()
        .insert(MenuButton::DataParent);
    if let Some(p) = &v.parent {
        let open = ui::button(
            c,
            theme,
            row,
            "studio.data.open_parent",
            "Open",
            Some(Icon::File),
            None,
            ButtonKind::Ghost,
            StudioCommand::Assets(AssetCmd::Open(p.clone())),
            true,
        );
        c.entity(open).insert(Tooltip::new("Open the parent"));
        ui::button(
            c,
            theme,
            row,
            "studio.data.no_parent",
            "Remove",
            Some(Icon::Close),
            None,
            ButtonKind::Ghost,
            StudioCommand::Data(DataCmd::SetParent(None)),
            !v.read_only,
        );
    }
    if !v.chain.is_empty() {
        let chain = v
            .chain
            .iter()
            .map(|p| name_of(p).trim_end_matches(".data.ron"))
            .chain(std::iter::once("this"))
            .collect::<Vec<_>>()
            .join("  \u{2192}  ");
        let l = ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("chain: {chain}"),
        );
        c.entity(l).insert(ui::tid("studio.data.chain"));
    }
}

fn problems(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &DataView) {
    for (i, p) in v.problems.iter().enumerate() {
        let (icon, color) = match p.severity {
            Severity::Error => (Icon::Error, token::STATUS_ERROR),
            _ => (Icon::Warning, token::STATUS_WARNING),
        };
        let line = p.line;
        let row = ui::clickable_row(
            c,
            theme,
            col,
            Node {
                padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            StudioCommand::OpenDocument {
                rel: v.rel.clone(),
                line,
            },
        );
        c.entity(row).insert((
            ui::tid(format!("studio.data.problem.{i}")),
            Tooltip::new("Show the line in the Text view"),
        ));
        ui::icon(c, theme, row, icon, 12.0, color.clone());
        ui::label(c, theme, row, TextRole::Small, color, &p.message);
        if let Some(l) = line {
            ui::label(
                c,
                theme,
                row,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("line {l}"),
            );
        }
    }
}

fn where_used(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &DataView) {
    heading(
        c,
        theme,
        col,
        format!("Children ({})", v.children.len()),
        "studio.data.children",
    );
    if v.children.is_empty() {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "No data asset inherits from this one.",
        );
    }
    for (i, p) in v.children.iter().enumerate() {
        link(c, theme, col, format!("studio.data.child.{i}"), p, "");
    }
    heading(
        c,
        theme,
        col,
        format!("Used by ({})", v.used_by.len()),
        "studio.data.used_by",
    );
    if v.used_by.is_empty() {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Nothing else points at this asset.",
        );
    }
    for (i, u) in v.used_by.iter().enumerate() {
        let lines = u
            .lines
            .iter()
            .map(|l| format!("line {l}"))
            .collect::<Vec<_>>()
            .join(", ");
        link(
            c,
            theme,
            col,
            format!("studio.data.user.{i}"),
            &u.path,
            &lines,
        );
    }
    if !v.uses.is_empty() {
        heading(
            c,
            theme,
            col,
            format!("Uses ({})", v.uses.len()),
            "studio.data.uses",
        );
        for (i, u) in v.uses.iter().enumerate() {
            let note = if u.resolved { "" } else { "missing" };
            link(
                c,
                theme,
                col,
                format!("studio.data.use.{i}"),
                &u.target,
                note,
            );
        }
    }
}

// ---- the menus --------------------------------------------------------------------------------

/// The parent menu of the active data asset: no parent, or one of the project's data assets of
/// the same type.
pub fn parent_menu(world: &World) -> Vec<MenuItem> {
    let studio = world.resource::<Studio>();
    let mut items: Vec<MenuItem> = vec![MenuEntry::new(NO_PARENT, "No parent").into()];
    let all = studio.parent_candidates();
    if !all.is_empty() {
        items.push(MenuItem::Separator);
    }
    for p in all {
        items.push(
            MenuEntry::new(p.clone(), name_of(&p).to_string())
                .shortcut(p)
                .into(),
        );
    }
    items
}

/// The types a new data asset can be of, for the New menu: the game's first, then Bevy's and
/// Prism's.
pub fn type_menu(world: &World) -> Vec<MenuItem> {
    let registry = world.resource::<AppTypeRegistry>().read();
    data_types(&registry)
        .into_iter()
        .map(|i| {
            MenuEntry::new(i.path.clone(), i.short.clone())
                .shortcut(i.category.clone())
                .into()
        })
        .collect()
}

/// The name a data asset is made with for the type chosen by its path: the short name when no
/// other type has it, else the whole path.
pub fn type_choice(world: &World, path: &str) -> Option<String> {
    let registry = world.resource::<AppTypeRegistry>().read();
    let all: Vec<ComponentInfo> = data_types(&registry);
    let me = all.iter().find(|i| i.path == path)?;
    let unique = all.iter().filter(|i| i.short == me.short).count() == 1;
    Some(if unique {
        me.short.clone()
    } else {
        me.path.clone()
    })
}
