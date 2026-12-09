//! Details of the selected entity: one section per component, its fields built **from the type
//! registry's own schema** ([`prism_scene::schema`], bead `prism-studio-nq1.29`).
//!
//! Every control writes to the **document** (a [`SceneCmd::SetField`]), one line of the file, and
//! the control keeps showing what was typed: Details is not built again after an edit of its own
//! (it would take the control from under the pointer), only after something else changed the
//! document (an undo, another selection, a reload).
//!
//! A field the file does not set shows the type's **default** and is tagged *Default*; one the file
//! sets is tagged *From file*, and its reset arrow writes the default. Controls: a number is a
//! `NumberField` (range from the field's `RangeInclusive` attribute), a vector a `VectorField`, a
//! rotation three angles in degrees, a `Color` the colour field, an enum a segmented control or a
//! dropdown with its payload fields below, an `Option` a switch, an asset handle its path, and
//! anything else (lists, maps, tuples, opaque types) its RON text, parsed when it is valid.

use std::collections::HashSet;
use std::sync::Arc;

use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::notes::{NotesChanged, spawn_notes_field};
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, EnumSpec, MenuEntry, MenuItem, MenuOrigin, MenuSpec, NumberSpec, RowInit, Tooltip,
    ValueSource, open_menu, spawn_color_field, spawn_enum_field, spawn_number_field,
    spawn_property_row, spawn_toggle_field, spawn_vector_field,
};
use prism_scene::Value;
use prism_scene::reflect::{default_value, find_type};
use prism_scene::schema::{
    ComponentInfo, FieldTy, Ty, VariantShape, VariantTy, component, components,
};
use prism_scene::spawn::adapters;

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::scene_model::SceneCmd;
use crate::ui;

/// What a control of Details edits.
#[derive(Component, Clone, Debug)]
pub struct SceneField {
    /// The entity.
    pub id: String,
    /// The component's key in the file.
    pub comp: String,
    /// The struct fields from the component down to the value.
    pub path: Vec<String>,
    /// What kind of control it is.
    pub kind: FieldKind,
    /// If the value is inside an enum variant or an `Option` at `path`: where.
    pub sub: Option<Sub>,
    /// The value at `path` when the control was built (used when the file does not have it).
    pub base: Option<Value>,
}

/// A place inside an enum or option value.
#[derive(Clone, Debug, PartialEq)]
pub enum Sub {
    /// A named field of the current struct variant.
    Name(String),
    /// A field of the current tuple variant by position.
    Index(usize),
    /// The inside of `Some(..)`.
    Inner,
}

/// The kinds of control.
#[derive(Clone, Debug)]
pub enum FieldKind {
    /// A number.
    Number {
        /// Whole numbers.
        integer: bool,
    },
    /// A switch.
    Bool,
    /// A string.
    Str,
    /// An asset path.
    Asset,
    /// `n` numbers as a tuple.
    Vector(usize),
    /// Three Euler angles (radians in the file).
    Rotation,
    /// A colour.
    Color,
    /// An enum: its variants with the value each starts with.
    Variant(Vec<(String, Value)>),
    /// An `Option`'s switch: the value `Some` starts with.
    Option(Value),
    /// RON text.
    Raw,
    /// The entity's display name.
    Name,
}

/// A component of the selected entity, ready to draw.
pub struct CompView {
    /// Its key in the file.
    pub key: String,
    /// Its short name.
    pub short: String,
    /// Its doc comment.
    pub docs: Option<String>,
    /// Its schema, or why there is none.
    pub ty: Result<Ty, String>,
    /// What the file sets.
    pub value: Value,
    /// The default of the type, if it has one.
    pub default: Option<Value>,
    /// A Studio adapter stands in for it.
    pub adapter: bool,
}

/// Everything Details draws, read once (the builder has no `World`).
pub struct DetailsView {
    /// The entity's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// How many entities are selected: only the primary is shown.
    pub selected: usize,
    /// Its components, in file order.
    pub comps: Vec<CompView>,
    /// Closed sections.
    pub closed: HashSet<String>,
    /// The scene an instance comes from.
    pub instance: Option<String>,
    /// What spawning the entity reported.
    pub problems: Vec<String>,
    /// The name field takes the focus when it is built (a rename was asked for).
    pub focus_name: bool,
}

/// Reads what Details needs from the Studio and the type registry.
pub fn view(world: &World) -> Option<DetailsView> {
    let studio = world.resource::<Studio>();
    let st = &studio.scene;
    let scene = st.scene.as_ref()?;
    let e = scene.get(st.primary()?)?;
    let registry = world.resource::<AppTypeRegistry>().read();
    let adapters = adapters();
    let comps = e
        .components
        .iter()
        .map(|c| {
            if let Some(a) = adapters.iter().find(|a| a.name == c.ty) {
                return CompView {
                    key: c.ty.clone(),
                    short: a.name.to_string(),
                    docs: Some(a.docs.to_string()),
                    ty: Ok(a.ty.clone()),
                    value: c.value.clone(),
                    default: Some(a.default.clone()),
                    adapter: true,
                };
            }
            match component(&registry, &c.ty) {
                Ok((info, ty)) => CompView {
                    key: c.ty.clone(),
                    short: info.short,
                    docs: info.docs,
                    ty: Ok(ty),
                    value: c.value.clone(),
                    default: find_type(&registry, &c.ty).ok().and_then(default_value),
                    adapter: false,
                },
                Err(err) => CompView {
                    key: c.ty.clone(),
                    short: c.ty.rsplit("::").next().unwrap_or(&c.ty).to_string(),
                    docs: None,
                    ty: Err(err.to_string()),
                    value: c.value.clone(),
                    default: None,
                    adapter: false,
                },
            }
        })
        .collect();
    let problems = st
        .spawn
        .problems
        .iter()
        .filter(|(id, _)| *id == e.id)
        .map(|(_, m)| m.clone())
        .collect();
    Some(DetailsView {
        id: e.id.clone(),
        name: e.name.clone(),
        selected: st.selection.len(),
        comps,
        closed: st.closed_sections.clone(),
        instance: e.instance.as_ref().map(|i| i.of.clone()),
        problems,
        focus_name: st.renaming.as_deref() == Some(&e.id),
    })
}

/// The components the Add menu offers for the entity: not already on it, with a default (or an
/// adapter), by crate.
pub fn addable(world: &World, present: &[String]) -> Vec<(ComponentInfo, Value)> {
    let registry = world.resource::<AppTypeRegistry>().read();
    let mut out: Vec<(ComponentInfo, Value)> = Vec::new();
    for a in adapters() {
        if present.iter().any(|p| p == a.name) {
            continue;
        }
        out.push((
            ComponentInfo {
                path: a.name.to_string(),
                short: a.name.to_string(),
                docs: Some(a.docs.to_string()),
                category: "studio".into(),
                has_default: true,
            },
            a.default.clone(),
        ));
    }
    for info in components(&registry) {
        if !info.has_default
            || present
                .iter()
                .any(|p| prism_scene::sdm::same_type(p, &info.path))
        {
            continue;
        }
        out.push((info, Value::Unit));
    }
    out
}

// ---- building -------------------------------------------------------------------------------

fn id_of(parts: &[&str]) -> String {
    parts.join(".")
}

/// A button that opens a menu instead of sending a command.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuButton {
    /// Add a component to the selected entity.
    Add,
    /// Create an entity.
    Create,
}

/// The name field: take the focus when built.
#[derive(Component, Clone, Copy, Debug)]
pub struct NameFocus(pub bool);

/// Builds Details for the selected entity into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &DetailsView) {
    // The header: the name (a text field), the id, the state.
    let head = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::new(Val::Px(12.0), Val::Px(12.0), Val::Px(8.0), Val::Px(6.0)),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let name = spawn_notes_field(c, theme, head, "studio.details.name", &v.name, 1.0);
    c.entity(name).insert((
        SceneField {
            id: v.id.clone(),
            comp: String::new(),
            path: vec![],
            kind: FieldKind::Name,
            sub: None,
            base: None,
        },
        NameFocus(v.focus_name),
    ));
    let meta = ui::hbox(c, head, 8.0);
    ui::label(
        c,
        theme,
        meta,
        TextRole::MonoSmall,
        token::TEXT_TERTIARY,
        format!("id: {}", v.id),
    );
    if v.selected > 1 {
        ui::label(
            c,
            theme,
            meta,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{} selected: showing the last", v.selected),
        );
    }
    if let Some(of) = &v.instance {
        ui::label(
            c,
            theme,
            meta,
            TextRole::Caption,
            token::ACCENT_TOOLS,
            format!("instance of {of} (overrides arrive with S8)"),
        );
    }
    for p in &v.problems {
        let row = ui::hbox(c, head, 6.0);
        ui::icon(c, theme, row, Icon::Warning, 12.0, token::STATUS_WARNING);
        ui::label(c, theme, row, TextRole::Caption, token::STATUS_WARNING, p);
    }
    for comp in &v.comps {
        section(c, theme, parent, v, comp);
    }
    let add = c
        .spawn((
            Node {
                padding: UiRect::all(Val::Px(12.0)),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let b = ui::button(
        c,
        theme,
        add,
        "studio.details.add",
        "Add component",
        Some(Icon::Plus),
        None,
        ButtonKind::Secondary,
        StudioCommand::Scene(SceneCmd::Deselect),
        true,
    );
    // The button opens the menu below it; it does not send the placeholder command.
    c.entity(b)
        .remove::<crate::ui::StudioButton>()
        .insert(MenuButton::Add);
}

fn section(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &DetailsView, comp: &CompView) {
    let key = format!("{}/{}", v.id, comp.key);
    let open = !v.closed.contains(&key);
    let head = ui::clickable_row(
        c,
        theme,
        parent,
        Node {
            height: Val::Px(theme.metrics().row + 4.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            flex_shrink: 0.0,
            border: UiRect::top(Val::Px(1.0)),
            ..default()
        },
        StudioCommand::Scene(SceneCmd::ToggleSection(key)),
    );
    c.entity(head).insert((
        BorderColor::all(theme.color(token::BORDER_SUBTLE)),
        ui::tid(id_of(&["studio.details.section", &comp.short])),
    ));
    if let Some(d) = &comp.docs {
        c.entity(head).insert(Tooltip::new(d.clone()));
    }
    ui::icon(
        c,
        theme,
        head,
        if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        },
        12.0,
        token::TEXT_SECONDARY,
    );
    ui::label(
        c,
        theme,
        head,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        &comp.short,
    );
    if comp.adapter {
        ui::label(
            c,
            theme,
            head,
            TextRole::Caption,
            token::ACCENT_TOOLS,
            "Studio adapter",
        );
    }
    c.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(head),
    ));
    let rm = ui::clickable_row(
        c,
        theme,
        head,
        Node {
            width: Val::Px(22.0),
            height: Val::Px(22.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
        StudioCommand::Scene(SceneCmd::RemoveComponent(comp.key.clone())),
    );
    c.entity(rm).insert((
        ui::tid(id_of(&["studio.details.remove", &comp.short])),
        Tooltip::new(format!("Remove {}", comp.short)),
    ));
    ui::icon(c, theme, rm, Icon::Close, 12.0, token::TEXT_SECONDARY);
    if !open {
        return;
    }
    let body = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                width: Val::Percent(100.0),
                padding: UiRect::bottom(Val::Px(6.0)),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let cx = Cx {
        id: v.id.clone(),
        comp: comp.key.clone(),
        short: comp.short.clone(),
    };
    match &comp.ty {
        Err(why) => {
            ui::label(
                c,
                theme,
                body,
                TextRole::Caption,
                token::STATUS_WARNING,
                format!("Kept as written: {why}"),
            );
            ui::label(
                c,
                theme,
                body,
                TextRole::MonoSmall,
                token::TEXT_TERTIARY,
                comp.value.to_ron(),
            );
        }
        Ok(Ty::Struct { fields, .. }) => {
            if fields.is_empty() {
                ui::label(
                    c,
                    theme,
                    body,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    "No fields.",
                );
            }
            for f in fields {
                field(
                    c,
                    theme,
                    body,
                    &cx,
                    std::slice::from_ref(&f.name),
                    f,
                    Cur {
                        file: comp.value.field(&f.name),
                        default: comp.default.as_ref().and_then(|d| d.field(&f.name)),
                    },
                    None,
                    0,
                );
            }
        }
        Ok(other) => {
            // A component that is not a struct (a newtype, an enum): one control for the value.
            let f = FieldTy {
                name: comp.short.clone(),
                ty: other.clone(),
                docs: comp.docs.clone(),
                range: None,
            };
            let file = (!matches!(comp.value, Value::Unit)).then_some(&comp.value);
            field(
                c,
                theme,
                body,
                &cx,
                &[],
                &f,
                Cur {
                    file,
                    default: comp.default.as_ref(),
                },
                None,
                0,
            );
        }
    }
}

struct Cx {
    id: String,
    comp: String,
    short: String,
}

#[derive(Clone, Copy)]
struct Cur<'a> {
    /// What the file sets.
    file: Option<&'a Value>,
    /// The type's default.
    default: Option<&'a Value>,
}

impl<'a> Cur<'a> {
    fn effective(&self) -> Option<&'a Value> {
        self.file.or(self.default)
    }
}

fn nested<'a>(cur: Cur<'a>, name: &str) -> Cur<'a> {
    Cur {
        file: cur.file.and_then(|v| v.field(name)),
        default: cur.default.and_then(|v| v.field(name)),
    }
}

fn variant_name(v: &Value) -> Option<&str> {
    match v {
        Value::Ident(n) | Value::Tuple(Some(n), _) | Value::Struct(Some(n), _) => Some(n),
        _ => None,
    }
}

/// The value a type starts with when nothing is known about it.
pub fn default_for(ty: &Ty) -> Value {
    match ty {
        Ty::Bool => Value::Bool(false),
        Ty::Int { .. } => Value::Int(0),
        Ty::Float => Value::Float(0.0),
        Ty::Str | Ty::Handle { .. } => Value::Str(String::new()),
        Ty::Char => Value::Char('a'),
        Ty::Vector { n, integer } => Value::Tuple(
            None,
            (0..*n)
                .map(|_| {
                    if *integer {
                        Value::Int(0)
                    } else {
                        Value::Float(0.0)
                    }
                })
                .collect(),
        ),
        Ty::Rotation => Value::Tuple(
            Some("Euler".into()),
            vec![Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)],
        ),
        Ty::Color => color_value(LinearRgba::WHITE),
        Ty::Option(_) => Value::Option(None),
        Ty::List(_) | Ty::Array(..) => Value::List(vec![]),
        Ty::Map(..) => Value::Map(vec![]),
        Ty::Enum { variants, .. } => variants.first().map(variant_default).unwrap_or(Value::Unit),
        Ty::Tuple { items, .. } => Value::Tuple(None, items.iter().map(default_for).collect()),
        Ty::Struct { .. } | Ty::Unit | Ty::Entity | Ty::Opaque { .. } | Ty::Recursive { .. } => {
            Value::Unit
        }
    }
}

fn variant_default(v: &VariantTy) -> Value {
    match &v.shape {
        VariantShape::Unit => Value::Ident(v.name.clone()),
        VariantShape::Tuple(items) => Value::Tuple(
            Some(v.name.clone()),
            items.iter().map(default_for).collect(),
        ),
        VariantShape::Struct(fields) => Value::Struct(
            Some(v.name.clone()),
            fields
                .iter()
                .map(|f| (f.name.clone(), default_for(&f.ty)))
                .collect(),
        ),
    }
}

/// A colour value as the file writes it: `Srgba((red: …, green: …, blue: …, alpha: …))`.
pub fn color_value(c: LinearRgba) -> Value {
    let s = Srgba::from(c);
    Value::Tuple(
        Some("Srgba".into()),
        vec![Value::Struct(
            None,
            vec![
                ("red".into(), Value::Float((s.red + 0.0) as f64)),
                ("green".into(), Value::Float((s.green + 0.0) as f64)),
                ("blue".into(), Value::Float((s.blue + 0.0) as f64)),
                ("alpha".into(), Value::Float((s.alpha + 0.0) as f64)),
            ],
        )],
    )
}

/// A colour as the control shows it.
pub fn color_of(v: &Value) -> Option<LinearRgba> {
    let Value::Tuple(Some(space), items) = v else {
        return None;
    };
    let Some(Value::Struct(_, f)) = items.first() else {
        return None;
    };
    let g = |k: &str| {
        f.iter()
            .find(|(n, _)| n == k)
            .and_then(|(_, v)| v.as_f64())
            .map(|x| x as f32)
    };
    match space.as_str() {
        "Srgba" => Some(
            Srgba::new(
                g("red")?,
                g("green")?,
                g("blue")?,
                g("alpha").unwrap_or(1.0),
            )
            .into(),
        ),
        "LinearRgba" => Some(LinearRgba::new(
            g("red")?,
            g("green")?,
            g("blue")?,
            g("alpha").unwrap_or(1.0),
        )),
        _ => None,
    }
}

fn vec4_of(v: Option<&Value>) -> Vec4 {
    let items = v.and_then(Value::items).unwrap_or(&[]);
    let g = |i: usize| items.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    Vec4::new(g(0), g(1), g(2), g(3))
}

#[allow(clippy::too_many_arguments)]
fn field(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    cx: &Cx,
    path: &[String],
    f: &FieldTy,
    cur: Cur,
    sub: Option<Sub>,
    depth: usize,
) {
    let eff = cur.effective();
    let label = f.name.replace('_', " ");
    let row_id = id_of(&[
        "studio.details",
        &cx.short,
        &path.join("."),
        &sub.as_ref().map_or(String::new(), |s| format!("{s:?}")),
    ]);
    let modified = match (cur.file, cur.default) {
        (Some(a), Some(b)) => a != b,
        (Some(_), None) => true,
        _ => false,
    };
    let init = RowInit {
        modified: Some(modified),
        source: Some(if cur.file.is_some() {
            ValueSource::File
        } else {
            ValueSource::Default
        }),
        path: Some(format!("{}/{}", cx.short, path.join("."))),
        wide: matches!(f.ty, Ty::Color),
        ..default()
    };
    let docs = f.docs.as_deref();
    let make = |kind: FieldKind, base: Option<Value>| SceneField {
        id: cx.id.clone(),
        comp: cx.comp.clone(),
        path: path.to_vec(),
        kind,
        sub: sub.clone(),
        base,
    };
    let row = |c: &mut Commands| {
        spawn_property_row(
            c,
            theme,
            parent,
            row_id.clone(),
            &label,
            Pillar::Tools,
            docs,
            init.clone(),
        )
        .1
    };
    match &f.ty {
        // A struct inside a struct: a caption row, then its own fields.
        Ty::Struct { fields, .. } if depth < 3 => {
            ui::label(
                c,
                theme,
                parent,
                TextRole::SmallStrong,
                token::TEXT_SECONDARY,
                format!("   {label}"),
            );
            for sf in fields {
                let mut p = path.to_vec();
                p.push(sf.name.clone());
                field(
                    c,
                    theme,
                    parent,
                    cx,
                    &p,
                    sf,
                    nested(cur, &sf.name),
                    sub.clone(),
                    depth + 1,
                );
            }
        }
        Ty::Bool => {
            let slot = row(c);
            let t = spawn_toggle_field(
                c,
                theme,
                slot,
                format!("{row_id}.value"),
                eff.and_then(Value::as_bool).unwrap_or(false),
                cur.default.and_then(Value::as_bool),
                Pillar::Tools,
            );
            c.entity(t).insert(make(FieldKind::Bool, eff.cloned()));
        }
        Ty::Int { .. } | Ty::Float => {
            let integer = matches!(f.ty, Ty::Int { .. });
            let slot = row(c);
            let spec = NumberSpec {
                precision: if integer { 0 } else { 3 },
                integer,
                step: integer.then_some(1.0),
                range: f.range.map(|(a, b)| (a as f32, b as f32)),
                min: f.range.map(|(a, _)| a as f32),
                max: f.range.map(|(_, b)| b as f32),
                default: cur.default.and_then(Value::as_f64).map(|x| x as f32),
                pillar: Pillar::Tools,
                ..default()
            };
            let value = eff.and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let n = spawn_number_field(c, theme, slot, format!("{row_id}.value"), spec, value);
            c.entity(n)
                .insert(make(FieldKind::Number { integer }, eff.cloned()));
        }
        Ty::Str | Ty::Handle { .. } => {
            let slot = row(c);
            let text = eff.and_then(Value::as_str).unwrap_or("");
            let n = spawn_notes_field(c, theme, slot, format!("{row_id}.value"), text, 1.0);
            let kind = if matches!(f.ty, Ty::Handle { .. }) {
                FieldKind::Asset
            } else {
                FieldKind::Str
            };
            c.entity(n).insert(make(kind, eff.cloned()));
        }
        Ty::Vector { n, integer } => {
            let slot = row(c);
            let spec = NumberSpec {
                precision: if *integer { 0 } else { 3 },
                integer: *integer,
                range: f.range.map(|(a, b)| (a as f32, b as f32)),
                pillar: Pillar::Tools,
                ..default()
            };
            let w = spawn_vector_field(
                c,
                theme,
                slot,
                format!("{row_id}.value"),
                *n,
                spec,
                vec4_of(eff),
                cur.default.map(|d| vec4_of(Some(d))),
                false,
            );
            c.entity(w)
                .insert(make(FieldKind::Vector(*n), eff.cloned()));
        }
        Ty::Rotation => {
            let slot = row(c);
            let spec = NumberSpec {
                precision: 1,
                angle: true,
                pillar: Pillar::Tools,
                ..default()
            };
            let w = spawn_vector_field(
                c,
                theme,
                slot,
                format!("{row_id}.value"),
                3,
                spec,
                vec4_of(eff),
                cur.default.map(|d| vec4_of(Some(d))),
                false,
            );
            c.entity(w).insert(make(FieldKind::Rotation, eff.cloned()));
        }
        Ty::Color => {
            let slot = row(c);
            let w = spawn_color_field(
                c,
                theme,
                slot,
                format!("{row_id}.value"),
                eff.and_then(color_of).unwrap_or(LinearRgba::WHITE),
                cur.default.and_then(color_of),
            );
            c.entity(w).insert(make(FieldKind::Color, eff.cloned()));
        }
        Ty::Enum { variants, .. } => {
            let slot = row(c);
            let current = eff.and_then(variant_name).unwrap_or("");
            let selected = variants.iter().position(|v| v.name == current).unwrap_or(0);
            let spec = EnumSpec::new(variants.iter().map(|v| v.name.clone())).default_index(
                cur.default
                    .and_then(variant_name)
                    .and_then(|d| variants.iter().position(|v| v.name == d))
                    .unwrap_or(0),
            );
            let e = spawn_enum_field(c, theme, slot, format!("{row_id}.value"), spec, selected);
            c.entity(e).insert(make(
                FieldKind::Variant(
                    variants
                        .iter()
                        .map(|v| (v.name.clone(), variant_default(v)))
                        .collect(),
                ),
                eff.cloned(),
            ));
            let Some(variant) = variants.get(selected) else {
                return;
            };
            match &variant.shape {
                VariantShape::Tuple(items) => {
                    for (i, ty) in items.iter().enumerate() {
                        let item = FieldTy {
                            name: if items.len() == 1 {
                                format!("{} value", variant.name)
                            } else {
                                format!("{} {i}", variant.name)
                            },
                            ty: ty.clone(),
                            docs: None,
                            range: f.range,
                        };
                        let v = eff.and_then(Value::items).and_then(|it| it.get(i));
                        field(
                            c,
                            theme,
                            parent,
                            cx,
                            path,
                            &item,
                            Cur {
                                file: v,
                                default: v,
                            },
                            Some(Sub::Index(i)),
                            depth + 1,
                        );
                    }
                }
                VariantShape::Struct(fields) => {
                    for sf in fields {
                        let v = eff.and_then(|e| e.field(&sf.name));
                        field(
                            c,
                            theme,
                            parent,
                            cx,
                            path,
                            sf,
                            Cur {
                                file: v,
                                default: v,
                            },
                            Some(Sub::Name(sf.name.clone())),
                            depth + 1,
                        );
                    }
                }
                VariantShape::Unit => {}
            }
        }
        Ty::Option(inner) => {
            let slot = row(c);
            let some = matches!(eff, Some(Value::Option(Some(_))));
            let t = spawn_toggle_field(
                c,
                theme,
                slot,
                format!("{row_id}.value"),
                some,
                Some(false),
                Pillar::Tools,
            );
            c.entity(t).insert(make(
                FieldKind::Option(Value::Option(Some(Box::new(default_for(inner))))),
                eff.cloned(),
            ));
            if let Some(Value::Option(Some(v))) = eff {
                let item = FieldTy {
                    name: format!("{label} value"),
                    ty: (**inner).clone(),
                    docs: None,
                    range: f.range,
                };
                field(
                    c,
                    theme,
                    parent,
                    cx,
                    path,
                    &item,
                    Cur {
                        file: Some(v),
                        default: Some(v),
                    },
                    Some(Sub::Inner),
                    depth + 1,
                );
            }
        }
        _ => {
            // Lists, maps, tuples, opaque and anything else: the RON text.
            let slot = row(c);
            let text = eff.map(Value::to_ron).unwrap_or_default();
            let n = spawn_notes_field(c, theme, slot, format!("{row_id}.value"), &text, 1.0);
            c.entity(n).insert(make(FieldKind::Raw, eff.cloned()));
        }
    }
}

// ---- edits ------------------------------------------------------------------------------------

/// Sends the edit of a control: the whole value at `f.path`, or the one inside an enum or option.
fn edit(
    studio: &Studio,
    f: &SceneField,
    leaf: Value,
    gesture: Option<bool>,
    out: &mut MessageWriter<StudioCommand>,
) {
    let value = match &f.sub {
        None => leaf,
        Some(sub) => {
            // The value as the file has it now, else as it was when the control was built.
            let now = studio
                .scene
                .scene
                .as_ref()
                .and_then(|s| s.get(&f.id))
                .and_then(|e| e.component(&f.comp))
                .and_then(|c| {
                    if f.path.is_empty() {
                        Some(&c.value)
                    } else {
                        c.value.at(&f.path)
                    }
                })
                .cloned()
                .or_else(|| f.base.clone());
            let Some(mut whole) = now else { return };
            if !put(&mut whole, sub, leaf) {
                return;
            }
            whole
        }
    };
    out.write(StudioCommand::Scene(SceneCmd::SetField {
        id: f.id.clone(),
        ty: f.comp.clone(),
        path: f.path.clone(),
        value,
        gesture,
    }));
}

/// Puts `leaf` at `sub` inside `whole`.
fn put(whole: &mut Value, sub: &Sub, leaf: Value) -> bool {
    match (sub, whole) {
        (Sub::Name(n), Value::Struct(_, fields)) => {
            if let Some((_, v)) = fields.iter_mut().find(|(k, _)| k == n) {
                *v = leaf;
            } else {
                fields.push((n.clone(), leaf));
            }
            true
        }
        (Sub::Index(i), Value::Tuple(_, items)) if *i < items.len() => {
            items[*i] = leaf;
            true
        }
        (Sub::Inner, Value::Option(opt)) => {
            *opt = Some(Box::new(leaf));
            true
        }
        _ => false,
    }
}

/// A number changed.
pub fn on_number(
    ev: On<ValueChange<f32>>,
    fields: Query<&SceneField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.source) else { return };
    let FieldKind::Number { integer } = f.kind else {
        return;
    };
    let v = if integer {
        Value::Int(ev.value.round() as i64)
    } else {
        // Round to what the field shows so the file does not collect float noise.
        Value::Float(((ev.value as f64) * 1000.0).round() / 1000.0 + 0.0)
    };
    edit(&studio, f, v, Some(ev.is_final), &mut out);
}

/// A switch changed (a bool, or an option's `Some`).
pub fn on_toggle(
    ev: On<ValueChange<bool>>,
    fields: Query<&SceneField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.source) else { return };
    match &f.kind {
        FieldKind::Bool => edit(&studio, f, Value::Bool(ev.value), None, &mut out),
        FieldKind::Option(some) => {
            let v = if ev.value {
                some.clone()
            } else {
                Value::Option(None)
            };
            edit(&studio, f, v, None, &mut out);
        }
        _ => {}
    }
}

/// A vector or a rotation changed.
pub fn on_vector(
    ev: On<ValueChange<Vec4>>,
    fields: Query<&SceneField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.source) else { return };
    let v = match f.kind {
        FieldKind::Vector(n) => {
            // A vector of whole numbers keeps writing whole numbers.
            let ints = matches!(
                f.base
                    .as_ref()
                    .and_then(Value::items)
                    .and_then(|i| i.first()),
                Some(Value::Int(_))
            );
            Value::Tuple(
                None,
                (0..n)
                    .map(|i| {
                        if ints {
                            Value::Int(ev.value[i].round() as i64)
                        } else {
                            Value::Float(((ev.value[i] as f64) * 1000.0).round() / 1000.0 + 0.0)
                        }
                    })
                    .collect(),
            )
        }
        FieldKind::Rotation => Value::Tuple(
            Some("Euler".into()),
            (0..3)
                .map(|i| Value::Float(((ev.value[i] as f64) * 10000.0).round() / 10000.0 + 0.0))
                .collect(),
        ),
        _ => return,
    };
    edit(&studio, f, v, Some(ev.is_final), &mut out);
}

/// A colour changed.
pub fn on_color(
    ev: On<ValueChange<Color>>,
    fields: Query<&SceneField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.source) else { return };
    if matches!(f.kind, FieldKind::Color) {
        let lin: LinearRgba = ev.value.into();
        edit(&studio, f, color_value(lin), Some(ev.is_final), &mut out);
    }
}

/// An enum's variant was chosen.
pub fn on_variant(
    ev: On<ValueChange<usize>>,
    fields: Query<&SceneField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.source) else { return };
    if let FieldKind::Variant(options) = &f.kind
        && let Some((_, v)) = options.get(ev.value)
    {
        edit(&studio, f, v.clone(), None, &mut out);
    }
}

/// A text field changed: a name, a string, an asset path, or RON text.
pub fn on_text(
    ev: On<NotesChanged>,
    fields: Query<&SceneField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.entity) else { return };
    match &f.kind {
        FieldKind::Name => {
            out.write(StudioCommand::Scene(SceneCmd::Rename {
                id: f.id.clone(),
                name: ev.text.clone(),
            }));
        }
        FieldKind::Str | FieldKind::Asset => {
            edit(
                &studio,
                f,
                Value::Str(ev.text.clone()),
                Some(false),
                &mut out,
            );
        }
        FieldKind::Raw => {
            // Half-typed text that does not parse yet is left alone.
            if let Ok(v) = Value::parse(&ev.text) {
                edit(&studio, f, v, Some(false), &mut out);
            }
        }
        _ => {}
    }
}

// ---- the menus --------------------------------------------------------------------------------

/// Opens `items` under `target`.
pub fn open_below(world: &mut World, target: Entity, items: Vec<MenuItem>, search: bool) {
    let rect = {
        let (Some(c), Some(t)) = (
            world.get::<ComputedNode>(target),
            world.get::<UiGlobalTransform>(target),
        ) else {
            return;
        };
        screen_rect(c, t)
    };
    open_menu(
        world,
        target,
        MenuSpec {
            items: Arc::new(items),
            search,
        },
        MenuOrigin::Below(rect),
        None,
    );
}

/// The Add component menu of the selected entity: every component it does not have, by crate.
pub fn add_menu(world: &World) -> Vec<MenuItem> {
    let st = &world.resource::<Studio>().scene;
    let present: Vec<String> = st
        .scene
        .as_ref()
        .zip(st.primary())
        .and_then(|(s, id)| s.get(id))
        .map(|e| e.components.iter().map(|c| c.ty.clone()).collect())
        .unwrap_or_default();
    addable(world, &present)
        .into_iter()
        .map(|(info, _)| {
            MenuEntry::new(info.path.clone(), info.short.clone())
                .shortcut(info.category)
                .into()
        })
        .collect()
}

/// What an entry of the Add menu adds: its type path and starting value.
pub fn add_choice(world: &World, path: &str) -> Option<(String, Value)> {
    addable(world, &[])
        .into_iter()
        .find(|(i, _)| i.path == path)
        .map(|(i, v)| (i.path, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leaf_is_put_inside_an_enum_payload_or_an_option() {
        let mut v = Value::Struct(
            Some("Region".into()),
            vec![("width".into(), Value::Float(1.0))],
        );
        assert!(put(&mut v, &Sub::Name("height".into()), Value::Float(2.0)));
        assert!(put(&mut v, &Sub::Name("width".into()), Value::Float(9.0)));
        assert_eq!(v.to_ron(), "Region(width: 9.0, height: 2.0)");
        let mut t = Value::Tuple(Some("Fixed".into()), vec![Value::Float(1.0)]);
        assert!(put(&mut t, &Sub::Index(0), Value::Float(3.0)));
        assert!(!put(&mut t, &Sub::Index(4), Value::Float(3.0)));
        assert_eq!(t.to_ron(), "Fixed(3.0)");
        let mut o = Value::Option(Some(Box::new(Value::Int(1))));
        assert!(put(&mut o, &Sub::Inner, Value::Int(5)));
        assert_eq!(o.to_ron(), "Some(5)");
        assert!(!put(&mut Value::Unit, &Sub::Inner, Value::Int(1)));
    }

    #[test]
    fn colours_round_trip_through_their_file_form() {
        let c = LinearRgba::new(0.2, 0.4, 0.6, 1.0);
        let back = color_of(&color_value(c)).expect("a colour");
        assert!((back.red - c.red).abs() < 1e-4 && (back.blue - c.blue).abs() < 1e-4);
        assert_eq!(color_of(&Value::Int(1)), None);
        let lin =
            Value::parse("LinearRgba((red: 1.0, green: 0.5, blue: 0.0, alpha: 1.0))").unwrap();
        assert_eq!(color_of(&lin).map(|c| c.green), Some(0.5));
    }

    #[test]
    fn what_a_new_variant_starts_with() {
        let ty = Ty::Enum {
            path: "X".into(),
            variants: vec![
                VariantTy {
                    name: "Off".into(),
                    shape: VariantShape::Unit,
                    docs: None,
                },
                VariantTy {
                    name: "Fixed".into(),
                    shape: VariantShape::Tuple(vec![Ty::Float]),
                    docs: None,
                },
            ],
        };
        assert_eq!(default_for(&ty), Value::Ident("Off".into()));
        assert_eq!(
            variant_default(match &ty {
                Ty::Enum { variants, .. } => &variants[1],
                _ => unreachable!(),
            })
            .to_ron(),
            "Fixed(0.0)"
        );
        assert_eq!(
            default_for(&Ty::Vector {
                n: 3,
                integer: false
            })
            .to_ron(),
            "(0.0, 0.0, 0.0)"
        );
        assert_eq!(
            default_for(&Ty::Option(Box::new(Ty::Bool))).to_ron(),
            "None"
        );
        assert_eq!(default_for(&Ty::Rotation).to_ron(), "Euler(0.0, 0.0, 0.0)");
    }
}
