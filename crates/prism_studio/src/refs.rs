//! Reference fields (I6, §7.5): the Unity-style **object field** of Details, for every property
//! that points at something.
//!
//! * an **asset** (a `Handle<T>`, or an asset path in a game's own type or a Gobo `Asset<Kind>`
//!   export): a material, prefab, scene, data asset, texture, model, audio, script or shader;
//! * an **entity** (a Bevy `Entity`, or a Gobo `Entity` export): the id of an entity of the scene
//!   (`Ref("id")`, the Gobo grammar), or a running entity while the game plays.
//!
//! The field shows a thumbnail (a texture) or the kind's icon, the name and the type; a target
//! that is not there is red and says *missing*. `⌕` opens the kit's searchable menu of every
//! compatible asset or scene entity (arrow keys, Enter), `×` clears. A click reveals the target
//! (Assets, Hierarchy), a double click opens an asset. A drag from Assets or from the Hierarchy
//! lights the field when it fits and shows a red *not allowed* when it does not (the drop is then
//! refused with the reason). Every change is one undo step and goes through the same edit as a
//! typed value, so it works on a scene in Edit and on the running game in Play (live).
//!
//! The pure parts (what a value names, what a drag may be dropped on, which assets fit) are plain
//! functions with unit tests; the widget is built by [`spawn`] and refreshed by [`fill`].

use std::collections::HashSet;

use bevy::picking::cursor::EntityCursor;
use bevy::picking::events::{PointerClick, PointerDragDrop, PointerDragEnter, PointerDragLeave};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use bevy::window::SystemCursorIcon;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{MenuEntry, MenuItem, Tooltip};
use prism_scene::Value;

use crate::assets_ui::{Slot, ThumbCache};
use crate::browser::{AssetCmd, kind_icon};
use crate::commands::StudioCommand;
use crate::details_ui::SceneField;
use crate::drag::DragPayload;
use crate::model::Studio;
use crate::scene_model::SceneCmd;
use crate::ui;
use prism_studio_core::previews::{How, Plan};

/// What a reference field points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefKind {
    /// An asset of the project; the short type name of the handle (`Image`, `Material`, `Prefab`).
    Asset(String),
    /// An entity of the scene.
    Entity,
}

impl RefKind {
    /// The type as the field shows it.
    pub fn label(&self) -> String {
        match self {
            RefKind::Asset(a) => a.clone(),
            RefKind::Entity => "Entity".into(),
        }
    }
}

/// The field itself: on the entity that carries the [`SceneField`].
#[derive(Component, Clone, Debug)]
pub struct RefField {
    /// What it points at.
    pub kind: RefKind,
    /// The target now: an asset path, a scene entity id (`live:<bits>` for a running one), or
    /// nothing (`""`).
    pub target: String,
    /// The value is written as `Ref("id")` (Gobo's grammar) and not as the bare id.
    pub wrapped: bool,
    /// The part the picture and the texts are built under.
    pub body: Entity,
    /// The part that takes a click.
    pub chip: Entity,
}

/// The `⌕` button: the field it picks for.
#[derive(Component, Clone, Copy, Debug)]
pub struct RefPick(pub Entity);

/// The `×` button: the field it clears.
#[derive(Component, Clone, Copy, Debug)]
pub struct RefClear(pub Entity);

/// The clickable part of a field (name and picture).
#[derive(Component, Clone, Copy, Debug)]
pub struct RefChip(pub Entity);

/// The field as a drag target (the events of its parts bubble up to it): the field itself.
#[derive(Component, Clone, Copy, Debug)]
pub struct RefDrop(pub Entity);

/// The state of a field a drag is over: `true` accepts, `false` refuses.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefHot(pub bool);

/// The picture slot of a texture: filled once its thumbnail exists.
#[derive(Component, Clone, Debug)]
pub struct RefThumb {
    plan: Plan,
}

#[derive(Component)]
struct RefThumbDone;

// ---- what a value names -----------------------------------------------------------------------

/// The target a value names, and whether it is written as `Ref("..")`: a string, `Ref("id")`, a
/// running entity's bits, an `Option`'s payload. Nothing set is `("", true)`.
pub fn target_of(v: Option<&Value>) -> (String, bool) {
    match v {
        Some(Value::Str(s)) => (s.clone(), false),
        Some(Value::Tuple(_, items)) if items.len() == 1 => {
            let (t, _) = target_of(items.first());
            (t, true)
        }
        Some(Value::Int(n)) if *n >= 0 => (crate::live_value::live_id(*n as u64), false),
        Some(Value::Option(Some(inner))) => target_of(Some(inner)),
        _ => (String::new(), true),
    }
}

/// The value that names `target`: the asset path; for an entity `Ref("id")`, or the bare id the
/// field already used, or a running entity's bits.
pub fn value_for(kind: &RefKind, wrapped: bool, target: &str) -> Value {
    match kind {
        RefKind::Asset(_) => Value::Str(target.to_string()),
        RefKind::Entity => match crate::live_value::live_entity(target) {
            Some(bits) => Value::Int(bits as i64),
            None if wrapped => {
                Value::Tuple(Some("Ref".into()), vec![Value::Str(target.to_string())])
            }
            None => Value::Str(target.to_string()),
        },
    }
}

/// Whether an asset of the library's kind `kind` fits a handle (or a Gobo `Asset<..>`) of type
/// `asset`. A type the table does not know takes anything.
pub fn kind_fits(asset: &str, kind: &str) -> bool {
    match asset {
        "Image" | "Texture" => kind == "Texture",
        "Mesh" | "Scene" | "Gltf" | "GltfAsset" | "Model" => kind == "Model",
        "AudioSource" | "AudioSink" | "Audio" => kind == "Audio",
        "StandardMaterial" | "Material" | "PrismMaterial" | "DynamicSurfaceMaterial" => {
            kind == "Material"
        }
        "Shader" | "ShaderGraph" => kind == "Shader" || kind == "ShaderGraph",
        "SceneFile" | "Level" => kind == "Scene",
        "Prefab" | "PrefabFile" => kind == "Prefab",
        "DataFile" | "Data" => kind == "Data",
        "Vfx" | "VfxAsset" => kind == "Vfx",
        "Script" => kind == "Script",
        "Curve" => kind == "Curve",
        "Gradient" => kind == "Gradient",
        "InputMap" => kind == "InputMap",
        "Localization" => kind == "Localization",
        _ => true,
    }
}

/// What dropping `payload` on a field of `kind` writes, or why the field refuses it.
pub fn accepts(payload: &DragPayload, kind: &RefKind) -> Result<String, String> {
    match (payload, kind) {
        (DragPayload::Entities(ids), RefKind::Entity) => match ids.as_slice() {
            [one] => Ok(one.clone()),
            _ => Err("a field takes one entity".into()),
        },
        (DragPayload::Assets(items), RefKind::Asset(asset)) => match items.as_slice() {
            [(path, k)] if kind_fits(asset, k) => Ok(path.clone()),
            [(_, k)] => Err(format!(
                "a {asset} field does not take a {}",
                if k.is_empty() { "file" } else { k }
            )),
            _ => Err("a field takes one asset".into()),
        },
        (DragPayload::Entities(_), RefKind::Asset(asset)) => {
            Err(format!("a {asset} field takes an asset, not an entity"))
        }
        (DragPayload::Assets(_), RefKind::Entity) => {
            Err("an Entity field takes an entity of the scene, not an asset".into())
        }
        (DragPayload::Widget(_), _) => Err("a field does not take a widget".into()),
    }
}

/// An asset path without the label after `#` (`models/ship.glb#Scene0`).
fn file_of(path: &str) -> &str {
    path.split('#').next().unwrap_or(path)
}

/// The last part of a path.
fn name_of(path: &str) -> &str {
    let f = file_of(path);
    f.rsplit('/').next().unwrap_or(f)
}

// ---- what the field shows ---------------------------------------------------------------------

/// What a field draws for its target.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// The name (`shard_ship.mat.ron`, `Enemy 1.1`, or `None`).
    pub name: String,
    /// The type line (`Material`, `Entity`, or `missing`).
    pub ty: String,
    /// The icon, when there is no thumbnail.
    pub icon: Icon,
    /// The target is not there.
    pub missing: bool,
    /// Nothing is set.
    pub empty: bool,
    /// How the asset is previewed: its thumbnail (any kind that has one).
    pub thumb: Option<Plan>,
    /// The tooltip.
    pub tip: String,
}

fn missing_shown(name: String, tip: String) -> Shown {
    Shown {
        name,
        ty: "missing".into(),
        icon: Icon::Warning,
        missing: true,
        empty: false,
        thumb: None,
        tip,
    }
}

/// What a field of `kind` draws for `target`.
pub fn describe(studio: &Studio, kind: &RefKind, target: &str) -> Shown {
    if target.is_empty() {
        return Shown {
            name: "None".into(),
            ty: kind.label(),
            icon: match kind {
                RefKind::Asset(_) => Icon::File,
                RefKind::Entity => Icon::Group,
            },
            missing: false,
            empty: true,
            thumb: None,
            tip: format!("No {} set. Drop one here, or use the picker.", kind.label()),
        };
    }
    match kind {
        RefKind::Asset(asset) => {
            let file = file_of(target);
            let found = studio
                .session()
                .and_then(|s| {
                    s.with_library(|lib| {
                        lib.files()
                            .get(file)
                            .map(|i| (i.kind.clone(), i.hash.clone()))
                    })
                })
                .flatten();
            match found {
                Some((k, _hash)) => {
                    let plan = studio
                        .session()
                        .and_then(|s| s.preview_plan(file))
                        .filter(|p| !matches!(p.how, How::Icon(_)));
                    Shown {
                        name: name_of(target).to_string(),
                        ty: if asset.is_empty() || kind_fits(asset, k.as_str()) {
                            k.as_str().to_string()
                        } else {
                            // it is there, but not what the field is for
                            format!("{} (a {asset} is wanted)", k.as_str())
                        },
                        icon: kind_icon(&k),
                        missing: false,
                        empty: false,
                        thumb: plan,
                        tip: format!("{target}\nClick to show it in Assets, double click to open"),
                    }
                }
                None => missing_shown(
                    name_of(target).to_string(),
                    format!("Missing: `{target}` is not in the project's assets"),
                ),
            }
        }
        RefKind::Entity => {
            if let Some(bits) = crate::live_value::live_entity(target) {
                return match studio.play_view.live_rows.iter().find(|r| r.id == bits) {
                    Some(r) => Shown {
                        name: r.name.clone(),
                        ty: "Entity".into(),
                        icon: Icon::Group,
                        missing: false,
                        empty: false,
                        thumb: None,
                        tip: format!("Running entity {}", crate::play_ui::entity_label(bits)),
                    },
                    None => missing_shown(
                        crate::play_ui::entity_label(bits),
                        "Missing: that entity is not in the running game".into(),
                    ),
                };
            }
            match studio
                .scene
                .scene
                .as_ref()
                .and_then(|s| s.entities.iter().find(|e| e.id == target))
            {
                Some(e) => Shown {
                    name: if e.name.is_empty() {
                        e.id.clone()
                    } else {
                        e.name.clone()
                    },
                    ty: "Entity".into(),
                    icon: crate::scene_ui::row_icon(e),
                    missing: false,
                    empty: false,
                    thumb: None,
                    tip: format!("{}\nClick to select it in the Hierarchy", e.id),
                },
                None => missing_shown(
                    target.to_string(),
                    format!("Missing: `{target}` is not an entity of this scene"),
                ),
            }
        }
    }
}

// ---- what the picker lists --------------------------------------------------------------------

/// One thing a field can point at.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// The path or the entity id.
    pub id: String,
    /// The text.
    pub label: String,
    /// The right-hand text (the kind, or the id).
    pub detail: String,
    /// The icon.
    pub icon: Icon,
}

/// Every asset of the project a field of `kind` accepts, or every entity of the scene (the running
/// game's, while it plays and the field is live).
pub fn candidates(studio: &Studio, kind: &RefKind, live: bool) -> Vec<Candidate> {
    match kind {
        RefKind::Asset(asset) => {
            let mut out: Vec<Candidate> = studio
                .session()
                .and_then(|s| {
                    s.with_library(|lib| {
                        lib.files()
                            .iter()
                            .filter(|(_, i)| kind_fits(asset, i.kind.as_str()))
                            .map(|(p, i)| Candidate {
                                id: p.clone(),
                                label: p.clone(),
                                detail: i.kind.as_str().to_string(),
                                icon: kind_icon(&i.kind),
                            })
                            .collect()
                    })
                })
                .unwrap_or_default();
            out.sort_by(|a, b| a.id.cmp(&b.id));
            out
        }
        RefKind::Entity if live => studio
            .play_view
            .live_rows
            .iter()
            .map(|r| Candidate {
                id: crate::live_value::live_id(r.id),
                label: r.name.clone(),
                detail: crate::play_ui::entity_label(r.id),
                icon: Icon::Group,
            })
            .collect(),
        RefKind::Entity => studio
            .scene
            .scene
            .as_ref()
            .map(|s| {
                s.entities
                    .iter()
                    .map(|e| Candidate {
                        id: e.id.clone(),
                        label: if e.name.is_empty() {
                            e.id.clone()
                        } else {
                            e.name.clone()
                        },
                        detail: e.id.clone(),
                        icon: crate::scene_ui::row_icon(e),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// The picker menu of a field: `None`, then every candidate.
pub fn menu(world: &World, field: Entity) -> Vec<MenuItem> {
    let (Some(rf), Some(sf)) = (world.get::<RefField>(field), world.get::<SceneField>(field))
    else {
        return Vec::new();
    };
    let live = crate::live_value::live_entity(&sf.id).is_some();
    let mut items: Vec<MenuItem> = vec![MenuEntry::new("", "None").into()];
    items.extend(
        candidates(world.resource::<Studio>(), &rf.kind, live)
            .into_iter()
            .map(|c| {
                let e = MenuEntry::new(c.id.clone(), c.label.clone()).icon(c.icon);
                MenuItem::from(if c.detail == c.label {
                    e
                } else {
                    e.shortcut(c.detail)
                })
            }),
    );
    items
}

// ---- building ---------------------------------------------------------------------------------

/// The frame colours of a field: `(border, background)`.
fn frame(theme: &PrismTheme, missing: bool) -> (Color, Color) {
    if missing {
        (
            theme.color(token::STATUS_ERROR),
            theme.color_a(token::STATUS_ERROR, 0.12),
        )
    } else {
        (
            theme.color(token::BORDER_SUBTLE),
            theme.color(token::SURFACE_RAISED),
        )
    }
}

fn button_node() -> Node {
    Node {
        width: Val::Px(22.0),
        height: Val::Px(22.0),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        border_radius: BorderRadius::all(Val::Px(4.0)),
        ..default()
    }
}

/// Builds a reference field under `slot` and returns it (the entity that takes the
/// [`SceneField`]). `value` is what the document holds now; the picture, name and type are drawn
/// by [`fill`] right after.
pub fn spawn(
    c: &mut Commands,
    theme: &PrismTheme,
    slot: Entity,
    id: &str,
    kind: RefKind,
    value: Option<&Value>,
) -> Entity {
    let (target, wrapped) = target_of(value);
    let (border, bg) = frame(theme, false);
    let field = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                height: Val::Px(24.0),
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                padding: UiRect::left(Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BorderColor::all(border),
            BackgroundColor(bg),
            ui::tid(format!("{id}.field")),
            ChildOf(slot),
        ))
        .id();
    let chip = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
            EntityCursor::System(SystemCursorIcon::Pointer),
            ui::tid(format!("{id}.chip")),
            RefChip(field),
            ChildOf(field),
        ))
        .id();
    let body = c
        .spawn((
            Node {
                min_width: Val::Px(0.0),
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(chip),
        ))
        .id();
    let pick = ui::action_row(c, theme, field, button_node());
    c.entity(pick).insert((
        crate::details_ui::MenuButton::Asset,
        crate::details_ui::ApplyScope(None),
        RefPick(field),
        ui::tid(format!("{id}.pick")),
        Tooltip::new(match &kind {
            RefKind::Asset(a) => format!("Choose a {a} from the project"),
            RefKind::Entity => "Choose an entity of the scene".to_string(),
        }),
    ));
    c.entity(pick).despawn_related::<Children>();
    ui::icon(c, theme, pick, Icon::Search, 12.0, token::TEXT_SECONDARY);
    let clear = ui::action_row(c, theme, field, button_node());
    c.entity(clear).insert((
        RefClear(field),
        ui::tid(format!("{id}.clear")),
        Tooltip::new("Clear"),
    ));
    ui::icon(c, theme, clear, Icon::Close, 12.0, token::TEXT_SECONDARY);
    c.entity(field).insert((
        RefField {
            kind,
            target,
            wrapped,
            body,
            chip,
        },
        RefDrop(field),
    ));
    // what it shows is read from the Studio's state once the field exists
    c.queue(move |w: &mut World| fill(w, field, None));
    field
}

/// The picture, the name and the type under `body`.
fn fill_body(
    c: &mut Commands,
    theme: &PrismTheme,
    body: Entity,
    shown: &Shown,
    notice: Option<&str>,
) {
    let bad = shown.missing || notice.is_some();
    let tile = c
        .spawn((
            Node {
                width: Val::Px(18.0),
                height: Val::Px(18.0),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(Val::Px(3.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme.color_a(token::TEXT_SECONDARY, 0.12)),
            Pickable::IGNORE,
            ChildOf(body),
        ))
        .id();
    let tint = if bad {
        token::STATUS_ERROR
    } else if shown.empty {
        token::TEXT_TERTIARY
    } else {
        token::TEXT_SECONDARY
    };
    if let Some(plan) = &shown.thumb {
        c.entity(tile).insert(RefThumb { plan: plan.clone() });
    }
    let i = ui::icon(c, theme, tile, shown.icon, 12.0, tint);
    c.entity(i).insert(Pickable::IGNORE);
    let name_color = if bad {
        token::STATUS_ERROR
    } else if shown.empty {
        token::TEXT_TERTIARY
    } else {
        token::TEXT_PRIMARY
    };
    let n = ui::label(
        c,
        theme,
        body,
        TextRole::Body,
        name_color,
        shown.name.clone(),
    );
    c.entity(n).insert(Pickable::IGNORE);
    let (ty, ty_color) = match notice {
        Some(why) => (format!("not allowed: {why}"), token::STATUS_ERROR),
        None if shown.missing => ("missing".to_string(), token::STATUS_ERROR),
        None => (shown.ty.clone(), token::TEXT_TERTIARY),
    };
    let t = ui::label(c, theme, body, TextRole::Caption, ty_color, ty);
    c.entity(t).insert(Pickable::IGNORE);
}

/// Draws the field again for its target (and `notice`, a refused drag's reason).
pub fn fill(world: &mut World, field: Entity, notice: Option<&str>) {
    let Some(rf) = world.get::<RefField>(field).cloned() else {
        return;
    };
    let theme = world.resource::<PrismTheme>().clone();
    // A builder that holds the Studio out of the world (`sync_regions`' data view) cannot read it:
    // the field is drawn on the next frame.
    let Some(studio) = world.get_resource::<Studio>() else {
        world.entity_mut(field).insert(RefUnfilled);
        return;
    };
    let shown = describe(studio, &rf.kind, &rf.target);
    let kids: Vec<Entity> = world
        .get::<Children>(rf.body)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
    {
        let mut c = world.commands();
        fill_body(&mut c, &theme, rf.body, &shown, notice);
    }
    world.flush();
    let (border, bg) = if notice.is_some() {
        (
            theme.color(token::STATUS_ERROR),
            theme.color_a(token::STATUS_ERROR, 0.18),
        )
    } else {
        frame(&theme, shown.missing)
    };
    world
        .entity_mut(field)
        .insert((BorderColor::all(border), BackgroundColor(bg)));
    world
        .entity_mut(rf.chip)
        .insert(Tooltip::new(shown.tip.clone()));
}

// ---- editing ----------------------------------------------------------------------------------

/// Writes `target` into a field (a picker choice, a drop, the clear button): what typing it would
/// do, one undo step, and the field draws it at once (Details is not built again after an edit of
/// its own).
pub fn set(world: &mut World, field: Entity, target: &str) {
    let (Some(f), Some(rf)) = (
        world.get::<SceneField>(field).cloned(),
        world.get::<RefField>(field).cloned(),
    ) else {
        return;
    };
    let value = value_for(&rf.kind, rf.wrapped, target);
    let mut state: bevy::ecs::system::SystemState<(Res<Studio>, MessageWriter<StudioCommand>)> =
        bevy::ecs::system::SystemState::new(world);
    {
        let Ok((studio, mut out)) = state.get_mut(world) else {
            return;
        };
        crate::details_ui::edit(&studio, &f, value, None, &mut out);
    }
    state.apply(world);
    if let Some(mut rf) = world.get_mut::<RefField>(field) {
        rf.target = target.to_string();
    }
    fill(world, field, None);
}

// ---- observers --------------------------------------------------------------------------------

/// A click on the field pings the target in Assets or the Hierarchy (it scrolls into view and
/// pulses; nothing is selected, so Properties stays on the owner of the field); a double click opens
/// an asset or selects the entity.
pub fn on_click(
    ev: On<PointerClick>,
    chips: Query<&RefChip>,
    fields: Query<&RefField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    let Ok(RefChip(field)) = chips.get(ev.event_target()) else {
        return;
    };
    let Ok(rf) = fields.get(*field) else { return };
    if rf.target.is_empty() || describe(&studio, &rf.kind, &rf.target).missing {
        return;
    }
    match &rf.kind {
        RefKind::Asset(_) => {
            let path = file_of(&rf.target).to_string();
            // a click pings (Assets scrolls to it and pulses; the selection and Properties stay);
            // a double click opens it
            out.write(StudioCommand::Assets(if ev.count >= 2 {
                AssetCmd::Open(path)
            } else {
                AssetCmd::Ping(path)
            }));
        }
        RefKind::Entity => {
            // a running entity has no row of the scene to select
            if crate::live_value::live_entity(&rf.target).is_none() {
                out.write(StudioCommand::Scene(if ev.count >= 2 {
                    SceneCmd::Select {
                        id: rf.target.clone(),
                        extend: false,
                        range: false,
                    }
                } else {
                    SceneCmd::Ping(rf.target.clone())
                }));
            }
        }
    }
}

/// The `×` was pressed.
pub fn on_clear(ev: On<Activate>, clears: Query<&RefClear>, mut commands: Commands) {
    let Ok(RefClear(field)) = clears.get(ev.entity) else {
        return;
    };
    let field = *field;
    commands.queue(move |w: &mut World| set(w, field, ""));
}

/// What the drag in progress would do on `field`.
fn verdict(studio: &Studio, rf: &RefField) -> Option<Result<String, String>> {
    Some(accepts(&studio.payload()?, &rf.kind))
}

/// A drag enters a part of a field: it lights up when the drag fits, red when it does not.
pub fn on_drag_enter(ev: On<PointerDragEnter>, parts: Query<&RefDrop>, mut commands: Commands) {
    let Ok(RefDrop(field)) = parts.get(ev.event_target()) else {
        return;
    };
    let field = *field;
    commands.queue(move |w: &mut World| {
        let Some(rf) = w.get::<RefField>(field).cloned() else {
            return;
        };
        let Some(v) = verdict(w.resource::<Studio>(), &rf) else {
            return;
        };
        let theme = w.resource::<PrismTheme>().clone();
        match v {
            Ok(_) => {
                w.entity_mut(field).insert((
                    BorderColor::all(theme.color(token::ACCENT_TOOLS)),
                    BackgroundColor(theme.color_a(token::ACCENT_TOOLS, 0.28)),
                    RefHot(true),
                ));
            }
            Err(why) => {
                fill(w, field, Some(&why));
                w.entity_mut(field).insert(RefHot(false));
            }
        }
    });
}

/// A drag leaves a part of a field.
pub fn on_drag_leave(ev: On<PointerDragLeave>, parts: Query<&RefDrop>, mut commands: Commands) {
    let Ok(RefDrop(field)) = parts.get(ev.event_target()) else {
        return;
    };
    let field = *field;
    commands.queue(move |w: &mut World| cool(w, field));
}

/// Back to the resting look.
fn cool(world: &mut World, field: Entity) {
    if world.get::<RefHot>(field).is_none() {
        return;
    }
    world.entity_mut(field).remove::<RefHot>();
    fill(world, field, None);
}

/// A drag is dropped on a field: a fitting one is the value, any other is refused with its reason.
pub fn on_drop(
    mut ev: On<PointerDragDrop>,
    parts: Query<&RefDrop>,
    fields: Query<&RefField>,
    studio: Res<Studio>,
    mut commands: Commands,
) {
    let Ok(RefDrop(field)) = parts.get(ev.event_target()) else {
        return;
    };
    ev.propagate(false);
    let field = *field;
    let verdict = fields.get(field).ok().and_then(|rf| verdict(&studio, rf));
    commands.queue(move |w: &mut World| {
        cool(w, field);
        match verdict {
            Some(Ok(target)) => set(w, field, &target),
            Some(Err(why)) => crate::toasts::show(
                w,
                bevy_prism::inspector::widgets::kit::toast::ShowToast::warning(
                    "Cannot drop here",
                    why,
                ),
            ),
            None => {}
        }
    });
}

// ---- thumbnails -------------------------------------------------------------------------------

/// The keys of the pictures the fields and the open picker wait for (Assets drops queued work for
/// what it does not show).
pub fn wanted(world: &mut World) -> HashSet<String> {
    let mut keys: HashSet<String> = world
        .query_filtered::<&RefThumb, Without<RefThumbDone>>()
        .iter(world)
        .map(|t| t.plan.key.clone())
        .collect();
    keys.extend(world.resource::<PickerWanted>().0.iter().cloned());
    keys
}

/// What a picture slot shows once its thumbnail exists, `side` px square at most.
fn picture(world: &World, slot: &Slot, side: f32) -> Option<(Handle<Image>, f32, f32)> {
    let Slot::Ready(handle) = slot else {
        return None;
    };
    let size = world
        .resource::<Assets<Image>>()
        .get(handle)
        .map_or(UVec2::splat(1), |i| i.size());
    let (sw, sh) = (size.x.max(1) as f32, size.y.max(1) as f32);
    let k = (side / sw).min(side / sh);
    Some((handle.clone(), (sw * k).max(1.0), (sh * k).max(1.0)))
}

/// Asks for a plan's thumbnail.
fn ask(world: &mut World, plan: &Plan) {
    world.resource_scope(|world: &mut World, mut studio: Mut<Studio>| {
        let mut cache = world.resource_mut::<ThumbCache>();
        crate::assets_ui::request_plan(studio.bypass_change_detection(), &mut cache, plan);
    });
}

/// Fills the picture slots whose thumbnail exists, and asks for the others.
pub fn sync(world: &mut World) {
    let tiles: Vec<(Entity, Plan)> = world
        .query_filtered::<(Entity, &RefThumb), Without<RefThumbDone>>()
        .iter(world)
        .map(|(e, t)| (e, t.plan.clone()))
        .collect();
    for (tile, plan) in tiles {
        let slot = world.resource::<ThumbCache>().get(&plan.key).cloned();
        match slot {
            Some(Slot::Ready(handle)) => {
                let (handle, w, h) =
                    picture(world, &Slot::Ready(handle), 18.0).expect("a ready slot");
                let kids: Vec<Entity> = world
                    .get::<Children>(tile)
                    .map(|c| c.iter().collect())
                    .unwrap_or_default();
                for kid in kids {
                    world.entity_mut(kid).despawn();
                }
                world.spawn((
                    Node {
                        width: Val::Px(w),
                        height: Val::Px(h),
                        ..default()
                    },
                    ImageNode::new(handle),
                    Pickable::IGNORE,
                    ChildOf(tile),
                ));
                world.entity_mut(tile).insert(RefThumbDone);
            }
            // a card has no picture for a field this small: the kind's icon stays
            Some(Slot::Card(_)) | Some(Slot::Failed(_)) => {
                world.entity_mut(tile).insert(RefThumbDone);
            }
            Some(Slot::Pending) => {}
            None => ask(world, &plan),
        }
    }
    picker_thumbs(world);
}

/// The keys the open picker waits for.
#[derive(Resource, Default)]
pub struct PickerWanted(pub HashSet<String>);

/// The rows of the picker the thumbnails have been put on.
#[derive(Component)]
struct PickerThumbDone;

/// Most rows of an open picker that get a thumbnail (the rows are real entities: a project with
/// thousands of assets filters the list with the search field instead).
const PICKER_ROWS: usize = 80;

/// The picker is the kit's menu (Prism's, not changed here): once it is open each of its rows
/// that names an asset gets the asset's thumbnail in place of its icon.
fn picker_thumbs(world: &mut World) {
    use bevy_prism::inspector::widgets::kit::MenuItem;
    use bevy_prism::inspector::widgets::kit::menu::{MenuRoot, MenuRow};
    let menus: Vec<(Entity, std::sync::Arc<Vec<MenuItem>>)> = world
        .query::<(Entity, &MenuRoot)>()
        .iter(world)
        .filter(|(_, m)| world.get::<RefPick>(m.target).is_some())
        .map(|(e, m)| (e, m.items.clone()))
        .collect();
    let mut wanted = HashSet::new();
    for (root, items) in menus {
        let rows: Vec<Entity> = world
            .get::<Children>(root)
            .map(|c| {
                c.iter()
                    .filter(|k| world.get::<MenuRow>(*k).is_some())
                    .collect()
            })
            .unwrap_or_default();
        let entries: Vec<&bevy_prism::inspector::widgets::kit::MenuEntry> = items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Entry(e) => Some(e),
                MenuItem::Separator => None,
            })
            .collect();
        for (row, entry) in rows.into_iter().zip(entries).take(PICKER_ROWS) {
            if entry.id.is_empty() || world.get::<PickerThumbDone>(row).is_some() {
                continue;
            }
            let plan = world.resource_scope(|world: &mut World, mut cache: Mut<ThumbCache>| {
                cache.plan(world.resource::<Studio>(), &entry.id)
            });
            let Some(plan) = plan.filter(|p| !matches!(p.how, How::Icon(_))) else {
                world.entity_mut(row).insert(PickerThumbDone);
                continue;
            };
            wanted.insert(plan.key.clone());
            let slot = world.resource::<ThumbCache>().get(&plan.key).cloned();
            match slot {
                Some(slot @ Slot::Ready(_)) => {
                    let (handle, w, h) = picture(world, &slot, 20.0).expect("a ready slot");
                    // the icon column becomes the picture
                    let first = world.get::<Children>(row).and_then(|c| c.first().copied());
                    if let Some(icon) = first
                        && let Some(mut n) = world.get_mut::<Node>(icon)
                    {
                        n.display = Display::None;
                    }
                    let img = world
                        .spawn((
                            Node {
                                width: Val::Px(w),
                                height: Val::Px(h),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            ImageNode::new(handle),
                            Pickable::IGNORE,
                            ui::tid("studio.ref.picker.thumb"),
                        ))
                        .id();
                    world.entity_mut(row).insert_children(0, &[img]);
                    world.entity_mut(row).insert(PickerThumbDone);
                }
                Some(Slot::Card(_)) | Some(Slot::Failed(_)) => {
                    world.entity_mut(row).insert(PickerThumbDone);
                }
                Some(Slot::Pending) => {}
                None => ask(world, &plan),
            }
        }
    }
    world.resource_mut::<PickerWanted>().0 = wanted;
}

/// A field built while the Studio was out of the world: [`fill_unfilled`] draws it.
#[derive(Component)]
pub struct RefUnfilled;

fn fill_unfilled(world: &mut World) {
    if world.get_resource::<Studio>().is_none() {
        return;
    }
    let fields: Vec<Entity> = world
        .query_filtered::<Entity, With<RefUnfilled>>()
        .iter(world)
        .collect();
    for f in fields {
        if let Ok(mut e) = world.get_entity_mut(f) {
            e.remove::<RefUnfilled>();
            fill(world, f, None);
        }
    }
}

/// Registers the observers and the system.
pub fn plugin(app: &mut App) {
    app.init_resource::<PickerWanted>()
        .add_observer(on_click)
        .add_observer(on_clear)
        .add_observer(on_drag_enter)
        .add_observer(on_drag_leave)
        .add_observer(on_drop)
        .add_systems(Update, (sync.after(crate::assets_ui::sync), fill_unfilled));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(a: &str) -> RefKind {
        RefKind::Asset(a.into())
    }

    #[test]
    fn what_a_value_names() {
        assert_eq!(
            target_of(Some(&Value::Str("a/b.png".into()))),
            ("a/b.png".into(), false)
        );
        let r = Value::Tuple(Some("Ref".into()), vec![Value::Str("ship".into())]);
        assert_eq!(target_of(Some(&r)), ("ship".into(), true));
        assert_eq!(target_of(None), (String::new(), true));
        assert_eq!(target_of(Some(&Value::Int(7))).0, "live:7");
        // and back
        assert_eq!(value_for(&RefKind::Entity, true, "ship"), r);
        assert_eq!(
            value_for(&RefKind::Entity, false, "ship"),
            Value::Str("ship".into())
        );
        assert_eq!(value_for(&RefKind::Entity, true, "live:7"), Value::Int(7));
        assert_eq!(
            value_for(&asset("Image"), true, "a.png"),
            Value::Str("a.png".into())
        );
    }

    #[test]
    fn which_assets_fit() {
        assert!(kind_fits("Image", "Texture") && !kind_fits("Image", "Material"));
        assert!(kind_fits("Prefab", "Prefab") && !kind_fits("Prefab", "Model"));
        assert!(!kind_fits("Prefab", "Scene") && kind_fits("Level", "Scene"));
        assert!(kind_fits("DynamicSurfaceMaterial", "Material"));
        assert!(kind_fits("Data", "Data") && !kind_fits("Data", "Scene"));
        assert!(kind_fits("SomethingNew", "Anything"));
    }

    #[test]
    fn drops_are_accepted_or_refused() {
        let tex = DragPayload::Assets(vec![("t/a.png".into(), "Texture".into())]);
        let mat = DragPayload::Assets(vec![("m/a.mat.ron".into(), "Material".into())]);
        let two = DragPayload::Assets(vec![
            ("t/a.png".into(), "Texture".into()),
            ("t/b.png".into(), "Texture".into()),
        ]);
        let ent = DragPayload::Entities(vec!["ship".into()]);
        let many = DragPayload::Entities(vec!["a".into(), "b".into()]);
        assert_eq!(accepts(&tex, &asset("Image")), Ok("t/a.png".into()));
        assert!(
            accepts(&mat, &asset("Image"))
                .unwrap_err()
                .contains("does not take a Material")
        );
        assert!(accepts(&two, &asset("Image")).is_err());
        assert!(
            accepts(&ent, &asset("Material"))
                .unwrap_err()
                .contains("not an entity")
        );
        assert_eq!(accepts(&ent, &RefKind::Entity), Ok("ship".into()));
        assert!(accepts(&many, &RefKind::Entity).is_err());
        assert!(
            accepts(&tex, &RefKind::Entity)
                .unwrap_err()
                .contains("not an asset")
        );
    }

    #[test]
    fn names_drop_the_label_and_the_folder() {
        assert_eq!(name_of("models/ship.glb#Scene0"), "ship.glb");
        assert_eq!(file_of("models/ship.glb#Scene0"), "models/ship.glb");
    }
}
