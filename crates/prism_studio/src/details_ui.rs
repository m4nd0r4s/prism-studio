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
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use bevy::picking::events::PointerDragDrop;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::notes::{NotesChanged, spawn_notes_field};
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, EnumSpec, MenuEntry, MenuItem, MenuOrigin, MenuSpec, NumberSpec, RowInit, Tooltip,
    open_menu, spawn_color_field, spawn_enum_field, spawn_number_field, spawn_property_row,
    spawn_toggle_field, spawn_vector_field,
};
use prism_scene::Value;
use prism_scene::game_types::GameTypes;
use prism_scene::patch::{Address, ROOT};
use prism_scene::reflect::{FindError, default_value, find_type};
use prism_scene::resolve::{Layer, Link, Source, below_top, source_of};
use prism_scene::schema::{
    ComponentInfo, FieldTy, Ty, VariantShape, VariantTy, component, components,
};
use prism_scene::spawn::adapters;
use prism_studio_core::instance::Revert;

use crate::commands::StudioCommand;
use crate::data_model::DataCmd;
use crate::model::Studio;
use crate::play_ui::LiveCmd;
use crate::scene_model::SceneCmd;
use crate::ui;

/// The `id` of the controls of a data asset's view (S9): not an entity of a scene.
pub const DATA_ID: &str = ":data";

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
    /// On an instance: what a revert of this field gives (the value below the top layer, else the
    /// type's default). Setting exactly this value reverts the override instead of writing one.
    pub revert_to: Option<Value>,
    /// The control is an exposed parameter of the instance, not a component field.
    pub param: Option<String>,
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
    /// An entity of the scene (`Ref("id")`).
    Entity,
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
    /// The header's *Enabled* switch (the `Disabled` marker).
    Enabled,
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
    /// On an instance: what each link of the chain sets, base-most first.
    pub layers: Vec<Layer>,
    /// The entity is an instance (or inside one): fields have sources and revert.
    pub instance: bool,
    /// The material of the entity, for the per-instance fields.
    pub material: Option<MaterialView>,
    /// Multi-selection: the same component of the other selected entities, `(id, value)`.
    pub others: Vec<(String, Value)>,
    /// The Gobo script that declares it, when it is a behaviour.
    pub script: Option<ScriptSite>,
}

/// Where a behaviour is declared: its file (project-relative) and 1-based line.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptSite {
    pub rel: String,
    pub line: usize,
}

/// The site of the behaviour `name` in the project's scripts.
fn script_site(studio: &Studio, name: &str) -> Option<ScriptSite> {
    let b = studio.scripts.behaviour(name)?;
    let root = studio.session()?.project().root().to_path_buf();
    let rel = b.file.as_ref()?.strip_prefix(&root).ok()?;
    Some(ScriptSite {
        rel: rel.to_string_lossy().replace('\\', "/"),
        line: b.line,
    })
}

impl CompView {
    /// Whether the instance's own patch sets something in this component.
    pub fn overridden(&self) -> bool {
        self.layers
            .iter()
            .any(|l| l.src == prism_scene::resolve::Src::Top)
    }
}

/// A material of an instance: which of its fields are free per instance (§1.4.1).
pub struct MaterialView {
    /// The asset path.
    pub asset: String,
    /// `instances:` fields with their effective values.
    pub instances: Vec<(String, Value)>,
    /// `params:` fields: a different value needs its own material.
    pub params: Vec<(String, Value)>,
    /// The material is already the instance's own (made unique).
    pub unique: bool,
    /// The root of the chain is a Rust material whose `#[instance]` fields the Studio cannot see.
    pub typed: bool,
}

/// An exposed parameter of the instance's prefab.
pub struct ParamView {
    /// Its name (`tint`).
    pub name: String,
    /// The type as the prefab says (`Color`, `Float`).
    pub ty: String,
    /// Its documentation.
    pub doc: Option<String>,
    /// A range for a number.
    pub range: Option<(f64, f64)>,
    /// A unit.
    pub unit: Option<String>,
    /// Its value now.
    pub value: Option<Value>,
    /// Its source.
    pub source: Source,
    /// What a revert gives.
    pub below: Option<Value>,
}

/// What Details shows of an instance (or of the entity of a variant).
pub struct InstanceView {
    /// The instance entity's id, or `""` for a variant's own scene.
    pub host: String,
    /// The entity is the instance's root (the placement is its own).
    pub is_root: bool,
    /// The chain, base-most first (the prefab, then its variants).
    pub chain: Vec<Link>,
    /// How many overrides the instance has.
    pub overrides: usize,
    /// The prefab's exposed parameters.
    pub params: Vec<ParamView>,
    /// What went wrong with the instance.
    pub problems: Vec<String>,
    /// How many orphaned overrides it has.
    pub orphans: usize,
    /// What the prefab sealed on this entity: `(component, field path, by)`.
    pub sealed: Vec<(Option<String>, Vec<String>, String)>,
}

/// Everything Details draws, read once (the builder has no `World`).
pub struct DetailsView {
    /// The entity's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The entity is not disabled (D1).
    pub enabled: bool,
    /// How many entities are selected (more than one: the intersection, D1).
    pub selected: usize,
    /// The ids of the selection, primary last.
    pub ids: Vec<String>,
    /// Its components, in file order.
    pub comps: Vec<CompView>,
    /// Closed sections.
    pub closed: HashSet<String>,
    /// The scene an instance comes from.
    pub instance: Option<String>,
    /// The instance data, when the entity is an instance or inside one.
    pub inst: Option<InstanceView>,
    /// What spawning the entity reported.
    pub problems: Vec<String>,
    /// The name field takes the focus when it is built (a rename was asked for).
    pub focus_name: bool,
    /// Play mode: this is a running entity (PM1).
    pub live: Option<LiveHead>,
    /// Edit mode: components Bevy adds through `#[require]`, `(type name, required by)` (I2).
    pub implied: Vec<(String, String)>,
}

/// What Details adds to a running entity's view.
pub struct LiveHead {
    /// Where it came from, in words.
    pub origin: String,
    /// Spawned by code: its edits cannot be kept.
    pub runtime: bool,
    /// The values have not arrived yet.
    pub loading: bool,
    /// The entity is not in the running world any more (it was despawned since it was selected).
    pub gone: bool,
    /// The change set: one line per live edit, and whether Keep could write it into the scene.
    pub edits: Vec<(String, bool)>,
}

/// The text of an asset: an open document's, else the file's.
fn asset_text(studio: &Studio, asset: &str) -> Option<String> {
    let s = studio.session()?;
    let abs = s.project().resolve_asset(asset)?;
    if let Ok(rel) = s.docs().rel_of(&abs)
        && let Some(d) = s.docs().get(&rel)
    {
        return Some(d.text().to_string());
    }
    std::fs::read_to_string(abs).ok()
}

/// Reads what Details needs from the Studio and the type registry.
pub fn view(world: &World) -> Option<DetailsView> {
    if world.resource::<Studio>().bound() {
        return live_view(world);
    }
    let studio = world.resource::<Studio>();
    let st = &studio.scene;
    let scene = st.scene.as_ref()?;
    let e = scene.get(st.primary()?)?;
    let registry = world.resource::<AppTypeRegistry>().read();
    let adapters = adapters();
    let game = game_schema(studio);
    // An instance, or something inside one: what each link of the chain sets, and the chain.
    let ins = studio.inspect(&e.id);
    let comps = e
        .components
        .iter()
        .filter(|c| !prism_scene::sdm::same_type(&c.ty, "Disabled"))
        .map(|c| {
            let layers: Vec<Layer> = ins
                .as_ref()
                .map(|i| i.layers_of(&c.ty).to_vec())
                .unwrap_or_default();
            let instance = ins.is_some();
            let material = (instance && prism_scene::sdm::same_type(&c.ty, "Material"))
                .then(|| material_view(studio, &c.value))
                .flatten();
            if let Some(a) = adapters.iter().find(|a| a.name == c.ty) {
                return CompView {
                    key: c.ty.clone(),
                    short: a.name.to_string(),
                    docs: Some(a.docs.to_string()),
                    ty: Ok(a.ty.clone()),
                    value: c.value.clone(),
                    default: Some(a.default.clone()),
                    adapter: true,
                    layers,
                    instance,
                    material,
                    others: Vec::new(),
                    script: None,
                };
            }
            if let Some(b) = studio.scripts.behaviour(&c.ty) {
                return script_comp(studio, b, &c.ty, &c.value, e, layers, instance, material);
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
                    layers,
                    instance,
                    material,
                    others: Vec::new(),
                    script: None,
                },
                // A type the game defines, with its schema from the last build of the game.
                Err(FindError::Unknown(_))
                    if game.as_ref().is_some_and(|g| g.get(&c.ty).is_some()) =>
                {
                    let t = game
                        .as_ref()
                        .and_then(|g| g.get(&c.ty))
                        .expect("just found");
                    CompView {
                        key: c.ty.clone(),
                        short: t.info.short.clone(),
                        docs: t.info.docs.clone(),
                        ty: Ok(t.ty.clone()),
                        value: c.value.clone(),
                        default: t.default_value(),
                        adapter: false,
                        layers,
                        instance,
                        material,
                        others: Vec::new(),
                        script: None,
                    }
                }
                // A type the game defines and no build has described yet: shown by what its
                // values are, with tags and edits, and no validation (bead `nq1.97`).
                Err(_) if matches!(find_type(&registry, &c.ty), Err(FindError::Unknown(_))) => {
                    CompView {
                        key: c.ty.clone(),
                        short: c.ty.rsplit("::").next().unwrap_or(&c.ty).to_string(),
                        docs: Some(
                            "Defined by the game: the Studio does not have this type, so it shows \
                             what the file sets and does not check it."
                                .to_string(),
                        ),
                        ty: Ok(crate::data_model::infer(&c.value)),
                        value: match &c.value {
                            Value::Unit => Value::Struct(None, Vec::new()),
                            v => v.clone(),
                        },
                        default: None,
                        adapter: false,
                        layers,
                        instance,
                        material,
                        others: Vec::new(),
                        script: None,
                    }
                }
                Err(err) => CompView {
                    key: c.ty.clone(),
                    short: c.ty.rsplit("::").next().unwrap_or(&c.ty).to_string(),
                    docs: None,
                    ty: Err(err.to_string()),
                    value: c.value.clone(),
                    default: None,
                    adapter: false,
                    layers,
                    instance,
                    material,
                    others: Vec::new(),
                    script: None,
                },
            }
        })
        .collect();
    let (comps, ids) = intersect(st, scene, comps);
    let problems = st
        .spawn
        .problems
        .iter()
        .filter(|(id, _)| *id == e.id)
        .map(|(_, m)| m.clone())
        .collect();
    let inst = ins.as_ref().map(|ins| instance_view(studio, &e.id, ins));
    Some(DetailsView {
        id: e.id.clone(),
        name: e.name.clone(),
        enabled: !e.is_disabled(),
        selected: st.selection.len(),
        ids,
        comps,
        closed: st.closed_sections.clone(),
        instance: e.instance.as_ref().map(|i| i.of.clone()),
        inst,
        problems,
        focus_name: false,
        live: None,
        implied: implied_components(world, &registry, &e.components),
    })
}

/// The components the entity gets through `#[require]` on the ones the scene lists: `(short name,
/// required by)`, none of which is in the scene itself. The Edit World spawns the scene's
/// components with the engine's own rules, so the registry knows them (I2).
fn implied_components(
    world: &World,
    registry: &bevy::reflect::TypeRegistry,
    present: &[prism_scene::sdm::ComponentData],
) -> Vec<(String, String)> {
    let comps = world.components();
    let short = |p: &str| {
        p.rsplit("::")
            .next()
            .unwrap_or(p)
            .split('<')
            .next()
            .unwrap_or(p)
            .to_string()
    };
    let have: Vec<String> = present.iter().map(|c| short(&c.ty)).collect();
    let mut out: Vec<(String, String)> = Vec::new();
    for c in present {
        let Some(reg) = registry
            .iter()
            .find(|r| prism_scene::sdm::same_type(r.type_info().type_path(), &c.ty))
        else {
            continue;
        };
        let Some(id) = comps.get_valid_id(reg.type_id()) else {
            continue;
        };
        let Some(info) = comps.get_info(id) else {
            continue;
        };
        for rid in info.required_components().iter_ids() {
            if rid == id {
                continue;
            }
            let Some(ri) = comps.get_info(rid) else {
                continue;
            };
            // the engine strips component names in release builds: the registry names the type
            let path = ri
                .type_id()
                .and_then(|t| registry.get(t))
                .map(|r| r.type_info().type_path().to_string())
                .unwrap_or_else(|| ri.name().to_string());
            let name = short(&path);
            if name.is_empty()
                || name == "Disabled"
                || have.contains(&name)
                || out.iter().any(|(n, _)| *n == name)
            {
                continue;
            }
            out.push((name, short(&c.ty)));
        }
    }
    out.sort();
    out
}

/// A script behaviour as a component section: the type table of the script is its schema, the
/// exports are its fields (S11). The file keeps only what differs from the script's defaults.
#[allow(clippy::too_many_arguments)]
fn script_comp(
    studio: &Studio,
    b: &prism_studio_core::script::Behaviour,
    key: &str,
    value: &Value,
    entity: &prism_scene::sdm::SceneEntity,
    layers: Vec<Layer>,
    instance: bool,
    material: Option<MaterialView>,
) -> CompView {
    let table = &studio.scripts.table;
    let missing: Vec<&String> = b
        .requires
        .iter()
        .filter(|r| {
            !entity
                .components
                .iter()
                .any(|c| prism_scene::sdm::same_type(&c.ty, r))
        })
        .collect();
    let mut docs = if b.doc.is_empty() {
        format!("Gobo behaviour {}.", b.name)
    } else {
        b.doc.clone()
    };
    if !b.requires.is_empty() {
        docs.push_str(&format!("\nRequires {}", b.requires.join(", ")));
        if !missing.is_empty() {
            docs.push_str(&format!(
                " (missing: {})",
                missing
                    .iter()
                    .map(|m| m.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        docs.push('.');
    }
    CompView {
        key: key.to_string(),
        short: b.short.clone(),
        docs: Some(docs),
        ty: Ok(crate::scripts::behaviour_ty(b, table)),
        value: match value {
            Value::Unit => Value::Struct(None, Vec::new()),
            v => v.clone(),
        },
        default: Some(crate::scripts::behaviour_default(b)),
        adapter: false,
        layers,
        instance,
        material,
        others: Vec::new(),
        script: script_site(studio, key),
    }
}

/// With several entities selected: the components every one of them has (in the primary's
/// order), each with the other entities' values; the ids of the selection, primary last.
fn intersect(
    st: &crate::scene_model::SceneState,
    scene: &prism_scene::Scene,
    comps: Vec<CompView>,
) -> (Vec<CompView>, Vec<String>) {
    let ids = st.selection.clone();
    if ids.len() < 2 {
        return (comps, ids);
    }
    let primary = st.primary().map(str::to_string);
    let comps = comps
        .into_iter()
        .filter_map(|mut c| {
            let mut others = Vec::new();
            for id in ids.iter().filter(|i| Some(*i) != primary.as_ref()) {
                let v = scene.get(id)?.component(&c.key)?.value.clone();
                others.push((id.clone(), v));
            }
            c.others = others;
            Some(c)
        })
        .collect();
    (comps, ids)
}

/// The selected running entity, as Details draws a document's: the game's JSON read by the
/// component's schema (or by its shape when the Studio does not have the type).
fn live_view(world: &World) -> Option<DetailsView> {
    let studio = world.resource::<Studio>();
    let play = studio.session()?.play();
    let id = play.selected_entity()?;
    let row = play
        .snapshot()
        .and_then(|s| s.rows.iter().find(|r| r.id == id));
    let origin = match row.and_then(|r| r.origin.as_ref()) {
        Some(o) => format!(
            "scene entity {}{}",
            o.id,
            o.scene
                .as_deref()
                .map(|s| format!(" \u{b7} {}", s.rsplit('/').next().unwrap_or(s)))
                .unwrap_or_default()
        ),
        None => "runtime".to_string(),
    };
    let edits = play
        .live_changes()
        .iter()
        .map(|e| {
            (
                format!(
                    "{} \u{b7} {}{}   {} \u{2192} {}",
                    e.entity_name.clone().unwrap_or_else(|| "Entity".into()),
                    e.component,
                    e.field,
                    e.start,
                    e.current
                ),
                studio.keepable(e),
            )
        })
        .collect();
    let live = LiveHead {
        origin,
        runtime: row.is_some_and(|r| r.origin.is_none()),
        loading: play.entity().is_none_or(|e| e.id != id),
        gone: play.snapshot().is_some() && row.is_none(),
        edits,
    };
    let registry = world.resource::<AppTypeRegistry>().read();
    let game = game_schema(studio);
    let comps = play
        .entity()
        .filter(|e| e.id == id)
        .map(|e| {
            e.components
                .iter()
                .map(|c| {
                    let known = component(&registry, &c.path).ok().or_else(|| {
                        let t = game.as_ref()?.get(&c.path)?;
                        Some((t.info.clone(), t.ty.clone()))
                    });
                    // a Gobo behaviour of the entity: a dynamic component of the game, named
                    // `gobo::behaviour::<module>::<Type>`
                    let behaviour = c
                        .path
                        .strip_prefix("gobo::behaviour::")
                        .and_then(|n| studio.scripts.behaviour(n));
                    let (docs, ty, value) = match (&c.value, known) {
                        (None, _) if behaviour.is_some() => (
                            behaviour.map(|b| format!("Gobo behaviour {}. {}", b.short, b.doc)),
                            Err("a Gobo script: the running game does not report its fields; edit the exports in the scene".to_string()),
                            Value::Unit,
                        ),
                        (None, _) => (
                            None,
                            Err("Not reflected: add #[derive(Reflect)] + register to edit".to_string()),
                            Value::Unit,
                        ),
                        (Some(j), Some((info, ty))) => {
                            let v = crate::live_value::json_to_value(j, &ty);
                            (info.docs, Ok(ty), v)
                        }
                        (Some(j), None) => {
                            let v = crate::live_value::infer_value(j);
                            let v = match v {
                                Value::Unit => Value::Struct(None, Vec::new()),
                                v => v,
                            };
                            (
                                Some("Defined by the game: the Studio does not have this type, so it shows the value by its shape.".to_string()),
                                Ok(crate::data_model::infer(&v)),
                                v,
                            )
                        }
                    };
                    CompView {
                        key: c.path.clone(),
                        short: c.name.clone(),
                        docs,
                        ty,
                        value,
                        default: None,
                        adapter: false,
                        layers: Vec::new(),
                        instance: false,
                        material: None,
                        others: Vec::new(),
                        script: behaviour.and_then(|b| script_site(studio, &b.name)),
                    }
                })
                .collect::<Vec<_>>()
        })
        .map(|mut comps| {
            comps.sort_by_key(|c| crate::play_ui::detail_rank(&c.short));
            comps
        })
        .unwrap_or_default();
    Some(DetailsView {
        id: crate::live_value::live_id(id),
        name: play
            .entity()
            .filter(|e| e.id == id)
            .and_then(|e| e.name.clone())
            .or_else(|| row.and_then(|r| r.name.clone()))
            .unwrap_or_else(|| format!("Entity {}", crate::play_ui::entity_label(id))),
        enabled: true,
        selected: 1,
        ids: Vec::new(),
        comps,
        closed: studio.scene.closed_sections.clone(),
        instance: None,
        inst: None,
        problems: Vec::new(),
        implied: Vec::new(),
        focus_name: false,
        live: Some(live),
    })
}

fn material_view(studio: &Studio, value: &Value) -> Option<MaterialView> {
    let asset = match value {
        Value::Str(p) => p.clone(),
        v => v.field("asset").and_then(Value::as_str)?.to_string(),
    };
    let fields = prism_studio_core::matfields::material_fields(&asset, &|p| asset_text(studio, p))?;
    // Per-instance values as they are now: the entity's own over the material's default.
    let own = value.field("instance");
    let instances = fields
        .instances
        .iter()
        .map(|(k, d)| (k.clone(), own.and_then(|o| o.field(k)).unwrap_or(d).clone()))
        .collect();
    Some(MaterialView {
        unique: asset.contains(".mats/"),
        asset,
        instances,
        params: fields.params.clone(),
        typed: fields.typed,
    })
}

fn instance_view(studio: &Studio, id: &str, ins: &prism_scene::resolve::Inspected) -> InstanceView {
    let st = &studio.scene;
    let raw = st.source.as_ref();
    let target = raw.map(|r| prism_studio_core::instance::target_of(r, id));
    use prism_studio_core::instance::Target;
    let (host, is_root) = match &target {
        Some(Target::Entity(e)) => (e.clone(), true),
        Some(Target::Inside { host: Some(h), .. }) => (h.clone(), false),
        _ => (
            String::new(),
            raw.is_some_and(|r| r.base.is_some())
                && st
                    .scene
                    .as_ref()
                    .is_some_and(|s| s.get(id).is_some_and(|e| e.parent.is_none())),
        ),
    };
    let overrides = match (raw, host.as_str()) {
        (Some(r), "") => r.patch.len(),
        (Some(r), h) => r
            .get(h)
            .and_then(|e| e.instance.as_ref())
            .map_or(0, |i| i.overrides()),
        _ => 0,
    };
    let problems: Vec<String> = st
        .resolution
        .problems_of(&host)
        .map(|p| p.kind.to_string())
        .collect();
    let orphans = st
        .resolution
        .problems_of(&host)
        .filter(|p| matches!(p.kind, prism_scene::resolve::ProblemKind::Orphan { .. }))
        .count();
    let resolved = st.scene.as_ref();
    let params = ins
        .params
        .iter()
        .map(|p| {
            // The value and source of a parameter are those of the first field it binds.
            let probe = p.binds.first().and_then(|b| match b {
                Address::Path {
                    entity,
                    component: Some(comp),
                    field,
                } => {
                    let rid = if host.is_empty() {
                        if entity.first().map(String::as_str) == Some(ROOT) && entity.len() == 1 {
                            resolved?
                                .entities
                                .iter()
                                .find(|e| e.parent.is_none())
                                .map(|e| e.id.clone())?
                        } else {
                            entity.join(".")
                        }
                    } else if entity.first().map(String::as_str) == Some(ROOT) && entity.len() == 1
                    {
                        host.clone()
                    } else {
                        format!("{host}.{}", entity.join("."))
                    };
                    let value = resolved?
                        .get(&rid)?
                        .component(comp)?
                        .value
                        .at(field)
                        .cloned();
                    let bound = studio.inspect(&rid)?;
                    let layers = bound.layers_of(comp).to_vec();
                    Some((value, source_of(&layers, field), below_top(&layers, field)))
                }
                _ => None,
            });
            let (value, source, below) = probe.unwrap_or((None, Source::Default, None));
            ParamView {
                name: p.name.clone(),
                ty: p.ty.clone(),
                doc: p.doc.clone(),
                range: p.range,
                unit: p.unit.clone(),
                value,
                source,
                below,
            }
        })
        .collect();
    InstanceView {
        host,
        is_root,
        chain: ins.chain.clone(),
        overrides,
        params,
        problems,
        orphans,
        sealed: studio.seals_for(id),
    }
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
    /// Apply an instance's overrides to a link of its chain (the scope is the `ApplyScope` beside
    /// it).
    Apply,
    /// Choose the parent of the data asset in the document view (S9).
    DataParent,
    /// The Hierarchy's `Source ▾` (PM1).
    Source,
    /// The `⋮` menu of a component section (the component is the `ApplyScope` beside it).
    Component,
    /// The `⋮` menu of the entity header.
    Entity,
    /// The picker of an asset field (the `AssetPick` beside it).
    Asset,
}

/// The asset type a path's extension suggests (`Image` for `.png`); `None` when it does not look
/// like an asset path at all.
pub fn asset_type_of(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next()?;
    if path.contains(char::is_whitespace) || path.contains('\n') {
        return None;
    }
    let name = name.split('#').next().unwrap_or(name);
    let table: [(&[&str], &str); 8] = [
        (
            &[
                ".png", ".jpg", ".jpeg", ".ktx2", ".hdr", ".exr", ".webp", ".tga",
            ],
            "Image",
        ),
        (&[".glb", ".gltf"], "Scene"),
        (&[".ogg", ".wav", ".mp3", ".flac"], "AudioSource"),
        (&[".mat.ron"], "Material"),
        (&[".wesl", ".wgsl"], "Shader"),
        (&[".scene.ron"], "SceneFile"),
        (&[".prefab.ron"], "PrefabFile"),
        (&[".data.ron"], "DataFile"),
    ];
    table
        .iter()
        .find(|(exts, _)| {
            exts.iter()
                .any(|e| name.len() > e.len() && name.ends_with(e))
        })
        .map(|(_, t)| *t)
}

/// Whether an asset of kind `kind` fits a handle to `asset` (see [`crate::refs::kind_fits`]).
pub fn kind_fits(asset: &str, kind: &str) -> bool {
    crate::refs::kind_fits(asset, kind)
}

/// Details' body as a drop target for scripts (S11): the behaviour is added to the selection.
#[derive(Component, Clone, Copy, Debug)]
pub struct ScriptDrop;

/// A script dropped on Details' body.
pub fn on_script_drop(
    mut ev: On<PointerDragDrop>,
    zones: Query<(), With<ScriptDrop>>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
    mut commands: Commands,
) {
    if zones.get(ev.event_target()).is_err() || !studio.dragging_scripts() {
        return;
    }
    ev.propagate(false);
    let Some(id) = studio.scene.primary().map(str::to_string) else {
        return;
    };
    match studio.drop_plan(&crate::drag::Target::Row(id)) {
        Some(Ok(cmds)) => {
            for c in cmds {
                out.write(c);
            }
        }
        Some(Err(why)) => {
            commands.queue(move |w: &mut World| {
                crate::toasts::show(
                    w,
                    bevy_prism::inspector::widgets::kit::toast::ShowToast::warning(
                        "Cannot drop here",
                        why,
                    ),
                )
            });
        }
        None => {}
    }
}

/// What an Apply menu moves: one component's overrides, or all (`None`).
#[derive(Component, Clone, Debug)]
pub struct ApplyScope(pub Option<String>);

/// The name field: take the focus when built.
#[derive(Component, Clone, Copy, Debug)]
pub struct NameFocus(pub bool);

/// Builds Details for the selected entity into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &DetailsView) {
    if v.live.is_none() {
        c.entity(parent).insert(ScriptDrop);
    }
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
    if v.live.is_some() {
        // a running entity's name is the game's: structure edits are for the scene document
        let n = ui::label(
            c,
            theme,
            head,
            TextRole::Title,
            token::TEXT_PRIMARY,
            &v.name,
        );
        c.entity(n).insert(ui::tid("studio.details.name"));
    } else if v.selected > 1 {
        let n = ui::label(
            c,
            theme,
            head,
            TextRole::Title,
            token::TEXT_PRIMARY,
            multi_title(v),
        );
        c.entity(n).insert(ui::tid("studio.details.name"));
    } else {
        let name = spawn_notes_field(c, theme, head, "studio.details.name", &v.name, 1.0);
        c.entity(name).insert((
            SceneField {
                id: v.id.clone(),
                comp: String::new(),
                path: vec![],
                kind: FieldKind::Name,
                sub: None,
                base: None,
                revert_to: None,
                param: None,
            },
            NameFocus(v.focus_name),
        ));
    }
    let meta = wrap_row(c, head, 8.0);
    if let Some(l) = &v.live {
        let pill = c
            .spawn((
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(2.0)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(theme.color_a(token::STATUS_SUCCESS, 0.18)),
                ui::tid("studio.details.live"),
                ChildOf(meta),
            ))
            .id();
        c.spawn((
            Text::new("LIVE"),
            theme.text(TextRole::SmallStrong),
            TextColor(theme.color(token::STATUS_SUCCESS)),
            Tooltip::new("Live values").body(
                "These are the running game's values, read from it. An edit here changes the \
                 running game only; Keep writes it into the scene, Discard drops it.",
            ),
            ChildOf(pill),
        ));
        ui::fit_label(
            c,
            theme,
            meta,
            TextRole::Caption,
            if l.runtime {
                token::TEXT_SECONDARY
            } else {
                token::TEXT_TERTIARY
            },
            &l.origin,
        );
    } else {
        ui::label(
            c,
            theme,
            meta,
            TextRole::MonoSmall,
            token::TEXT_TERTIARY,
            format!("id: {}", v.id),
        );
    }
    if v.selected > 1 {
        ui::label(
            c,
            theme,
            meta,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Mixed values show \u{2014}; an edit sets them on all",
        );
    }
    if let Some(i) = &v.inst {
        instance_header(c, theme, parent, head, v, i);
    } else if let Some(of) = &v.instance {
        ui::label(
            c,
            theme,
            meta,
            TextRole::Caption,
            crate::theme::INSTANCE,
            format!("instance of {of}"),
        );
    }
    if v.live.is_none() {
        // the badge: what kind of entity this is (D1)
        let badge = match (&v.instance, &v.inst) {
            (Some(_), _) => Some("instance"),
            (None, Some(i)) if !i.host.is_empty() || !i.chain.is_empty() => Some("in an instance"),
            _ => None,
        };
        if let Some(b) = badge {
            let pill = c
                .spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(1.0)),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme.color(crate::theme::INSTANCE).with_alpha(0.18)),
                    ui::tid("studio.details.badge"),
                    ChildOf(meta),
                ))
                .id();
            c.spawn((
                Text::new(b),
                theme.text(TextRole::SmallStrong),
                TextColor(theme.color(crate::theme::INSTANCE)),
                ChildOf(pill),
            ));
        }
        // *Enabled*: Bevy's `Disabled` on the entity and its subtree, apart from the eye
        let en = ui::hbox(c, meta, 6.0);
        c.entity(en).insert(Node {
            margin: UiRect::left(Val::Auto),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            ..default()
        });
        ui::label(
            c,
            theme,
            en,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            "Enabled",
        );
        let t = spawn_toggle_field(
            c,
            theme,
            en,
            "studio.details.enabled",
            v.enabled,
            Some(true),
            Pillar::Tools,
        );
        c.entity(t).insert(SceneField {
            id: v.id.clone(),
            comp: String::new(),
            path: vec![],
            kind: FieldKind::Enabled,
            sub: None,
            base: None,
            revert_to: None,
            param: None,
        });
        menu_button(
            c,
            theme,
            meta,
            MenuButton::Entity,
            None,
            "studio.details.entity_menu".to_string(),
            "Entity menu",
        );
    }
    for p in &v.problems {
        warning_row(c, theme, head, p);
    }
    for comp in &v.comps {
        section(c, theme, parent, v, comp);
    }
    if let Some(l) = &v.live {
        if l.gone {
            ui::label(
                c,
                theme,
                parent,
                TextRole::Caption,
                token::STATUS_WARNING,
                "This entity is gone from the running world (the game despawned it).",
            );
        } else if l.loading && v.comps.is_empty() {
            ui::label(
                c,
                theme,
                parent,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "Reading the entity\u{2026}",
            );
        }
        change_set(c, theme, parent, l);
        return;
    }
    implied_section(c, theme, parent, v);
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

/// What the entity has beyond the scene's list, and what Edit mode cannot show: the components
/// `#[require]` brings in (a collapsed list, "required by X"), and a note that the game's own
/// systems add more once it runs (the Edit World does not run them).
fn implied_section(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &DetailsView) {
    let col = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                row_gap: Val::Px(2.0),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.details.implied"),
            ChildOf(parent),
        ))
        .id();
    if !v.implied.is_empty() {
        // collapsed unless the user opened it (the key is in the "closed" set when it is open)
        let key = format!("{}/@implied", v.id);
        let open = v.closed.contains(&key);
        let head = ui::clickable_row(
            c,
            theme,
            col,
            Node {
                height: Val::Px(theme.metrics().row),
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
            StudioCommand::Scene(SceneCmd::ToggleSection(key)),
        );
        c.entity(head)
            .insert(ui::tid("studio.details.implied.head"));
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
            token::TEXT_TERTIARY,
        );
        ui::label(
            c,
            theme,
            head,
            TextRole::SmallStrong,
            token::TEXT_SECONDARY,
            format!("Implied by the components ({})", v.implied.len()),
        );
        if open {
            for (name, by) in &v.implied {
                let row = ui::hbox(c, col, 8.0);
                c.entity(row)
                    .insert(ui::tid(id_of(&["studio.details.implied", name])));
                ui::label(c, theme, row, TextRole::Small, token::TEXT_SECONDARY, name);
                ui::label(
                    c,
                    theme,
                    row,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    format!("required by {by}"),
                );
            }
        }
    }
    let note = ui::note(
        c,
        theme,
        col,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Components the game's own systems add when it spawns this entity are not listed: the Edit World does not run the game's code. Press Play to see the live entity.",
    );
    c.entity(note).insert(ui::tid("studio.details.edit_note"));
}

/// A small `⋮` button that opens a menu (`kind`); `scope` is the component it is about.
pub(crate) fn menu_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    kind: MenuButton,
    scope: Option<String>,
    id: String,
    tip: &str,
) -> Entity {
    let b = ui::action_row(
        c,
        theme,
        parent,
        Node {
            width: Val::Px(22.0),
            height: Val::Px(22.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
    );
    c.entity(b).insert((
        kind,
        ApplyScope(scope),
        ui::tid(id),
        Tooltip::new(tip.to_string()),
    ));
    ui::icon(c, theme, b, Icon::More, 12.0, token::TEXT_SECONDARY);
    b
}

/// `3 entities`.
fn multi_title(v: &DetailsView) -> String {
    format!("{} entities", v.selected)
}

/// A row that wraps: a header line whose parts go to the next line instead of leaving the panel.
fn wrap_row(c: &mut Commands, parent: Entity, gap: f32) -> Entity {
    let row = ui::hbox(c, parent, gap);
    c.entity(row).insert(Node {
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(gap),
        row_gap: Val::Px(4.0),
        ..default()
    });
    row
}

/// A warning in a column: the icon and the text, which wraps.
fn warning_row(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: &str) {
    let row = c
        .spawn((
            Node {
                align_items: AlignItems::FlexStart,
                column_gap: Val::Px(6.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    ui::icon(c, theme, row, Icon::Warning, 12.0, token::STATUS_WARNING);
    let t = ui::note(
        c,
        theme,
        row,
        TextRole::Caption,
        token::STATUS_WARNING,
        text,
    );
    c.entity(t).insert(Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    });
}

/// The strip under a running entity's sections: the change set, with Keep and Discard.
fn change_set(c: &mut Commands, theme: &PrismTheme, parent: Entity, l: &LiveHead) {
    if l.edits.is_empty() {
        return;
    }
    let strip = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::top(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            ui::tid("studio.details.changes"),
            ChildOf(parent),
        ))
        .id();
    let head = ui::hbox(c, strip, 8.0);
    c.spawn((
        Text::new(format!(
            "Change set \u{b7} {} live edit{}",
            l.edits.len(),
            if l.edits.len() == 1 { "" } else { "s" }
        )),
        theme.text(TextRole::BodyStrong),
        TextColor(theme.color(token::STATUS_SUCCESS)),
        ChildOf(head),
    ));
    c.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(head),
    ));
    ui::button(
        c,
        theme,
        head,
        "studio.details.keep_all",
        "Keep all",
        None,
        None,
        ButtonKind::Secondary,
        StudioCommand::Live(LiveCmd::KeepAll),
        true,
    );
    ui::button(
        c,
        theme,
        head,
        "studio.details.discard_all",
        "Discard",
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Live(LiveCmd::DiscardAll),
        true,
    );
    for (i, (text, keepable)) in l.edits.iter().enumerate() {
        let row = ui::hbox(c, strip, 6.0);
        let r = ui::clickable_row(
            c,
            theme,
            row,
            Node {
                width: Val::Px(20.0),
                height: Val::Px(20.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            StudioCommand::Live(LiveCmd::Revert(i)),
        );
        c.entity(r).insert((
            Tooltip::new("Write the start value back"),
            ui::tid(format!("studio.details.revert_live.{i}")),
        ));
        ui::icon(c, theme, r, Icon::Reset, 12.0, token::TEXT_SECONDARY);
        ui::label(
            c,
            theme,
            row,
            TextRole::MonoSmall,
            if *keepable {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_TERTIARY
            },
            if *keepable {
                text.clone()
            } else {
                format!("{text}   (cannot be kept)")
            },
        );
    }
}

/// The name of a link of a chain: its own name, or its file's.
pub fn link_name(l: &Link) -> String {
    if l.name.is_empty() {
        l.path
            .rsplit('/')
            .next()
            .unwrap_or(&l.path)
            .split('.')
            .next()
            .unwrap_or(&l.path)
            .to_string()
    } else {
        l.name.clone()
    }
}

/// The header of an instance: what it is of, what it overrides, what is wrong, and the actions
/// (open the prefab, apply to it, revert everything), then the prefab's parameters.
fn instance_header(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    head: Entity,
    v: &DetailsView,
    i: &InstanceView,
) {
    let names: Vec<String> = i.chain.iter().rev().map(link_name).collect();
    let line = wrap_row(c, head, 6.0);
    ui::icon(c, theme, line, Icon::Link, 12.0, crate::theme::INSTANCE);
    let what = if i.is_root {
        format!("Instance of {}", names.join(" \u{2190} "))
    } else if i.host.is_empty() {
        format!("In {}", names.join(" \u{2190} "))
    } else {
        format!("Inside {} (a prefab: fields here are overrides)", i.host)
    };
    ui::fit_label(
        c,
        theme,
        line,
        TextRole::Caption,
        crate::theme::INSTANCE,
        what,
    );
    if i.overrides > 0 {
        let n = ui::label(
            c,
            theme,
            line,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            format!(
                "{} override{}",
                i.overrides,
                if i.overrides == 1 { "" } else { "s" }
            ),
        );
        c.entity(n).insert(ui::tid("studio.details.override_count"));
    }
    for p in &i.problems {
        warning_row(c, theme, head, p);
    }
    let actions = wrap_row(c, head, 6.0);
    if let Some(top) = i.chain.last() {
        ui::button(
            c,
            theme,
            actions,
            "studio.details.open_prefab",
            "Open prefab",
            Some(Icon::ExternalLink),
            None,
            ButtonKind::Secondary,
            StudioCommand::Scene(SceneCmd::OpenPrefab(top.path.clone())),
            true,
        );
    }
    if i.overrides > 0 {
        let b = ui::button(
            c,
            theme,
            actions,
            "studio.details.apply",
            "Apply to prefab",
            Some(Icon::Save),
            None,
            ButtonKind::Secondary,
            StudioCommand::Scene(SceneCmd::Deselect),
            true,
        );
        c.entity(b)
            .remove::<crate::ui::StudioButton>()
            .insert((MenuButton::Apply, ApplyScope(None)));
        ui::button(
            c,
            theme,
            actions,
            "studio.details.revert_all",
            "Revert all",
            Some(Icon::Reset),
            None,
            ButtonKind::Secondary,
            StudioCommand::Scene(SceneCmd::Revert {
                id: i.host_id(&v.id),
                what: Revert::All,
            }),
            true,
        );
    }
    if i.orphans > 0 {
        ui::button(
            c,
            theme,
            actions,
            "studio.details.clean_orphans",
            &format!("Clean up {} orphaned", i.orphans),
            Some(Icon::Trash),
            None,
            ButtonKind::Secondary,
            StudioCommand::Scene(SceneCmd::CleanOrphans(i.host.clone())),
            true,
        );
    }
    if i.is_root && !i.params.is_empty() {
        // The front panel of the prefab: shown first (§1.4).
        ui::label(
            c,
            theme,
            parent,
            TextRole::SmallStrong,
            token::TEXT_SECONDARY,
            "   Parameters",
        );
        let cx = Cx {
            id: v.id.clone(),
            comp: String::new(),
            short: "$".to_string(),
            layers: Vec::new(),
            instance: true,
            param: Some(String::new()),
            sealed: Vec::new(),
            others: Vec::new(),
        };
        for p in &i.params {
            param_row(c, theme, parent, &cx, p);
        }
    }
}

impl InstanceView {
    /// The id to revert or apply on: the instance's own entity (`""` for a variant, which the
    /// model reads as its own patch).
    fn host_id(&self, selected: &str) -> String {
        if self.host.is_empty() {
            selected.to_string()
        } else {
            self.host.clone()
        }
    }
}

fn param_ty(p: &ParamView) -> Ty {
    match p.ty.as_str() {
        "Float" => Ty::Float,
        "Int" => Ty::Int { signed: true },
        "Bool" => Ty::Bool,
        "Color" => Ty::Color,
        "String" | "Str" => Ty::Str,
        "Vec3" => Ty::Vector {
            n: 3,
            integer: false,
        },
        "Vec2" => Ty::Vector {
            n: 2,
            integer: false,
        },
        _ => Ty::Opaque { path: p.ty.clone() },
    }
}

/// One exposed parameter: a control like a field's, whose edits are `SetParam`.
fn param_row(c: &mut Commands, theme: &PrismTheme, parent: Entity, cx: &Cx, p: &ParamView) {
    let mut cx = Cx {
        id: cx.id.clone(),
        comp: String::new(),
        short: format!("${}", p.name),
        layers: Vec::new(),
        instance: true,
        param: Some(p.name.clone()),
        sealed: Vec::new(),
        others: Vec::new(),
    };
    cx.param = Some(p.name.clone());
    let f = FieldTy {
        name: p.name.clone(),
        ty: param_ty(p),
        docs: p.doc.clone(),
        range: p.range,
    };
    // The source and the value a revert gives come from the first field the parameter binds.
    let layers = vec![
        p.below.clone().map(|v| Layer {
            src: prism_scene::resolve::Src::File(String::new()),
            value: v,
        }),
        (p.source == Source::Overridden).then(|| Layer {
            src: prism_scene::resolve::Src::Top,
            value: p.value.clone().unwrap_or(Value::Unit),
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    cx.layers = layers;
    field(
        c,
        theme,
        parent,
        &cx,
        &[],
        &f,
        Cur {
            file: p.value.as_ref(),
            default: None,
        },
        None,
        0,
    );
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
    let title = crate::fields::friendly_component(&comp.short);
    // the friendly name is the title; the raw type is the line under it, then the docs
    let raw = if comp.key.is_empty() || comp.key == comp.short {
        comp.short.clone()
    } else {
        comp.key.clone()
    };
    c.entity(head)
        .insert(Tooltip::new(title.clone()).body(match &comp.docs {
            Some(d) => format!("{raw}\n{d}"),
            None => raw,
        }));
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
    let t = ui::fit_label(
        c,
        theme,
        head,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        &title,
    );
    c.entity(t).remove::<crate::fields::AutoTip>();
    if comp.adapter {
        ui::label(
            c,
            theme,
            head,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Studio adapter",
        );
    }
    if let Some(site) = &comp.script {
        // a Gobo behaviour: the script it comes from, one click from its declaration
        let file = site.rel.rsplit('/').next().unwrap_or(&site.rel);
        let chip = ui::clickable_row(
            c,
            theme,
            head,
            Node {
                height: Val::Px(20.0),
                padding: UiRect::axes(Val::Px(6.0), Val::Px(0.0)),
                column_gap: Val::Px(4.0),
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            StudioCommand::OpenDocument {
                rel: site.rel.clone(),
                line: Some(site.line),
            },
        );
        c.entity(chip).insert((
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            ui::tid(id_of(&["studio.details.script", &comp.short])),
            Tooltip::new(format!("Open {} at line {}", site.rel, site.line)),
        ));
        ui::icon(c, theme, chip, Icon::Code, 11.0, token::TEXT_SECONDARY);
        ui::label(
            c,
            theme,
            chip,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            format!("{file}:{}", site.line),
        );
    }
    c.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(head),
    ));
    if v.live.is_none() {
        menu_button(
            c,
            theme,
            head,
            MenuButton::Component,
            Some(comp.key.clone()),
            id_of(&["studio.details.menu", &comp.short]),
            "Component menu",
        );
    }
    if comp.instance && comp.overridden() {
        // The instance changes something here: a dot, and a way back (and down the chain).
        ui::icon(c, theme, head, Icon::Sliders, 11.0, crate::theme::INSTANCE);
        let rv = ui::clickable_row(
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
            StudioCommand::Scene(SceneCmd::Revert {
                id: v
                    .inst
                    .as_ref()
                    .map_or_else(|| v.id.clone(), |i| i.host_id(&v.id)),
                what: Revert::Component(comp.key.clone()),
            }),
        );
        c.entity(rv).insert((
            ui::tid(id_of(&["studio.details.revert", &comp.short])),
            Tooltip::new(format!("Revert {} to the prefab", comp.short)),
        ));
        ui::icon(c, theme, rv, Icon::Reset, 12.0, token::TEXT_SECONDARY);
        let ap = ui::action_row(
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
        );
        c.entity(ap).insert((
            MenuButton::Apply,
            ApplyScope(Some(comp.key.clone())),
            ui::tid(id_of(&["studio.details.apply", &comp.short])),
            Tooltip::new(format!("Apply {} to the prefab", comp.short)),
        ));
        ui::icon(c, theme, ap, Icon::Save, 12.0, token::TEXT_SECONDARY);
    }
    if v.live.is_none() {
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
    }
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
        layers: comp.layers.clone(),
        instance: comp.instance,
        param: None,
        sealed: v
            .inst
            .iter()
            .flat_map(|i| i.sealed.iter())
            .filter(|(c, _, _)| {
                c.as_deref()
                    .is_none_or(|c| prism_scene::sdm::same_type(c, &comp.key))
            })
            .map(|(_, f, by)| (f.clone(), by.clone()))
            .collect(),
        others: comp.others.clone(),
    };
    component_rows(c, theme, body, &cx, comp);
}

/// The rows of one component's fields: the material's per-instance fields, then the schema's
/// fields (or the text the file has when there is no schema). Used by Details and by the data
/// asset view (S9).
pub(crate) fn component_rows(
    c: &mut Commands,
    theme: &PrismTheme,
    body: Entity,
    cx: &Cx,
    comp: &CompView,
) {
    if let Some(m) = &comp.material {
        material_rows(c, theme, body, cx, m);
    }
    match &comp.ty {
        Err(why) if why.starts_with("Not reflected") => {
            // a component of the running game the Studio cannot read: a row, never a gap
            // the data is not reported: a quiet line, the reason in the tooltip
            let l = ui::note(
                c,
                theme,
                body,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "Read-only: the game does not report this component's fields.",
            );
            c.entity(l).insert((
                Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(crate::theme::PAD), Val::Px(2.0)),
                    ..default()
                },
                Tooltip::new(why.clone()),
                ui::tid(id_of(&["studio.details.unreflected", &comp.short])),
            ));
        }
        Err(why) => {
            let w = ui::note(
                c,
                theme,
                body,
                TextRole::Caption,
                token::STATUS_WARNING,
                format!("Kept as written: {why}"),
            );
            c.entity(w).insert(Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(crate::theme::PAD), Val::Px(2.0)),
                ..default()
            });
            match &comp.value {
                // a bare asset path (a type the Studio cannot read, `DynamicMaterial3d("..")`):
                // the reference field, not the RON text with its quotes (I6)
                Value::Str(s) if asset_type_of(s).is_some() => {
                    let f = FieldTy {
                        name: comp.short.clone(),
                        ty: Ty::Str,
                        docs: comp.docs.clone(),
                        range: None,
                    };
                    field(
                        c,
                        theme,
                        body,
                        cx,
                        &[],
                        &f,
                        Cur {
                            file: Some(&comp.value),
                            default: None,
                        },
                        None,
                        0,
                    );
                }
                _ => {
                    ui::label(
                        c,
                        theme,
                        body,
                        TextRole::MonoSmall,
                        token::TEXT_TERTIARY,
                        comp.value.to_ron(),
                    );
                }
            }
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
                    cx,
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
                cx,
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

/// A material of an instance: the fields that are free per instance (`#[instance]`, the batch
/// stays one draw, a bolt says so) and the ones that need the instance's own material (§1.4.1).
fn material_rows(c: &mut Commands, theme: &PrismTheme, body: Entity, cx: &Cx, m: &MaterialView) {
    let line = ui::hbox(c, body, 6.0);
    c.entity(line).insert(Node {
        padding: UiRect::axes(Val::Px(12.0), Val::Px(2.0)),
        column_gap: Val::Px(6.0),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    });
    ui::label(
        c,
        theme,
        line,
        TextRole::MonoSmall,
        token::TEXT_TERTIARY,
        &m.asset,
    );
    if m.unique {
        ui::label(
            c,
            theme,
            line,
            TextRole::Caption,
            token::ACCENT_TOOLS,
            "its own material",
        );
    }
    for (name, value) in &m.instances {
        let row = ui::hbox(c, body, 6.0);
        c.entity(row).insert(Node {
            padding: UiRect::axes(Val::Px(12.0), Val::Px(0.0)),
            flex_shrink: 0.0,
            ..default()
        });
        ui::icon(c, theme, row, Icon::Bolt, 11.0, token::ACCENT_TOOLS);
        ui::label(
            c,
            theme,
            row,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            "per-instance, batched",
        );
        let ty = match value {
            Value::Bool(_) => Ty::Bool,
            Value::Tuple(None, items) if items.len() >= 2 && items.len() <= 4 => Ty::Vector {
                n: items.len(),
                integer: false,
            },
            Value::Str(_) => Ty::Str,
            _ => Ty::Float,
        };
        let f = FieldTy {
            name: format!("instance {name}"),
            ty,
            docs: Some("A per-entity value of the material: free, the entities that share the material and the mesh stay one draw.".into()),
            range: None,
        };
        let path = vec!["instance".to_string(), name.clone()];
        let mut cx2 = Cx {
            id: cx.id.clone(),
            comp: cx.comp.clone(),
            short: cx.short.clone(),
            layers: cx.layers.clone(),
            instance: cx.instance,
            param: None,
            sealed: cx.sealed.clone(),
            others: cx.others.clone(),
        };
        cx2.short = format!("{}.{name}", cx.short);
        field(
            c,
            theme,
            body,
            &cx2,
            &path,
            &f,
            Cur {
                file: Some(value),
                default: None,
            },
            None,
            1,
        );
    }
    if !m.params.is_empty() {
        let row = ui::hbox(c, body, 6.0);
        c.entity(row).insert(Node {
            padding: UiRect::axes(Val::Px(12.0), Val::Px(2.0)),
            column_gap: Val::Px(6.0),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        });
        let names: Vec<&str> = m.params.iter().map(|(k, _)| k.as_str()).collect();
        ui::label(
            c,
            theme,
            row,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("Needs its own material: {}", names.join(", ")),
        );
        if m.unique {
            ui::button(
                c,
                theme,
                row,
                "studio.details.open_material",
                "Edit material",
                Some(Icon::ExternalLink),
                None,
                ButtonKind::Secondary,
                StudioCommand::Scene(SceneCmd::OpenPrefab(m.asset.clone())),
                true,
            );
        } else {
            ui::button(
                c,
                theme,
                row,
                "studio.details.make_unique",
                "Make unique",
                Some(Icon::Copy),
                None,
                ButtonKind::Secondary,
                StudioCommand::Scene(SceneCmd::MakeUnique {
                    id: cx.id.clone(),
                    comp: cx.comp.clone(),
                }),
                true,
            );
        }
    }
    if m.typed {
        ui::label(
            c,
            theme,
            body,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "   A Rust material: its #[instance] fields are not visible to the Studio yet.",
        );
    }
}

pub(crate) struct Cx {
    pub(crate) id: String,
    pub(crate) comp: String,
    pub(crate) short: String,
    /// On an instance: what each link sets in this component.
    pub(crate) layers: Vec<Layer>,
    /// The entity is an instance (or inside one).
    pub(crate) instance: bool,
    /// The controls are an exposed parameter's (`Some(name)`).
    pub(crate) param: Option<String>,
    /// Sealed by the prefab: `(field path, by)`; such a row is locked.
    pub(crate) sealed: Vec<(Vec<String>, String)>,
    /// Multi-selection: the same component of the other selected entities.
    pub(crate) others: Vec<(String, Value)>,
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

/// [`default_for`] with every field of a struct written: what a type without a `Default` needs.
fn every_field(ty: &Ty) -> Value {
    match ty {
        Ty::Struct { fields, .. } => Value::Struct(
            None,
            fields
                .iter()
                .map(|f| (f.name.clone(), every_field(&f.ty)))
                .collect(),
        ),
        _ => default_for(ty),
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

/// The em dash over a control that is mixed across the selection.
#[derive(Component, Clone, Copy, Debug)]
pub struct MixedMark;

/// The em dash over a control whose value differs across the selection. It lets the pointer
/// through: the control underneath still scrubs and types.
fn mixed_overlay(c: &mut Commands, theme: &PrismTheme, slot: Entity) {
    let o = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BorderColor::all(theme.color(token::TEXT_TERTIARY)),
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            Pickable::IGNORE,
            MixedMark,
            ChildOf(slot),
        ))
        .id();
    c.spawn((
        Text::new("\u{2014}"),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        Pickable::IGNORE,
        ChildOf(o),
    ));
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
    // On an instance a field has a source (a revert goes to what is below the instance's patch),
    // and its reset arrow writes that; a parent struct keeps passing the type's defaults down.
    let outer = cur;
    let inst_src = cx.instance.then(|| source_of(&cx.layers, path));
    let revert_to: Option<Value> = if cx.instance {
        below_top(&cx.layers, path).or_else(|| cur.default.cloned())
    } else {
        None
    };
    let cur = match (&inst_src, &revert_to) {
        (Some(_), r) => Cur {
            file: cur.file,
            default: r.as_ref(),
        },
        _ => cur,
    };
    let eff = cur.effective();
    let label = crate::fields::friendly_field(&f.name);
    let row_id = id_of(&[
        "studio.details",
        &cx.short,
        &path.join("."),
        &sub.as_ref().map_or(String::new(), |s| format!("{s:?}")),
    ]);
    let modified = match (&inst_src, cur.file, cur.default) {
        (Some(src), _, _) => *src == Source::Overridden,
        (None, Some(a), Some(b)) => a != b,
        (None, Some(_), None) => true,
        _ => false,
    };
    let sealed_by = cx
        .sealed
        .iter()
        .find(|(f, _)| path.starts_with(f))
        .map(|(_, by)| by.clone());
    let init = RowInit {
        disabled: sealed_by.map(|by| format!("sealed by {by}")),
        modified: Some(modified),
        // No coloured dot: where a value comes from is said by the bar and the reset arrow (it
        // differs from the default or from the prefab) and by the tooltip, not by a colour code.
        source: None,
        path: Some(format!("{}/{}", cx.short, path.join("."))),
        wide: matches!(f.ty, Ty::Color | Ty::Rotation)
            || matches!(f.ty, Ty::Vector { n, .. } if n >= 3),
        ..default()
    };
    // Several entities selected: the field differs from the primary's on some of them.
    let mixed: Option<String> = (!cx.others.is_empty() && cx.param.is_none())
        .then(|| {
            let here = eff.cloned();
            let theirs: Vec<Option<Value>> = cx
                .others
                .iter()
                .map(|(_, v)| v.at(path).cloned().or_else(|| cur.default.cloned()))
                .collect();
            theirs.iter().any(|t| *t != here).then(|| {
                std::iter::once(&here)
                    .chain(theirs.iter())
                    .map(|v| v.as_ref().map_or("default".to_string(), Value::to_ron))
                    .collect::<Vec<_>>()
                    .join(" \u{b7} ")
            })
        })
        .flatten();
    let docs_text: Option<String> = match (&mixed, f.docs.as_deref()) {
        (Some(m), Some(d)) => Some(format!("{d}\nMixed: {m}")),
        (Some(m), None) => Some(format!("Mixed: {m}")),
        (None, d) => d.map(str::to_string),
    };
    // the tooltip: the field's docs, where it comes from, and the raw name
    let raw = if path.is_empty() {
        cx.short.clone()
    } else {
        format!("{}.{}", cx.short, path.join("."))
    };
    let mut tip = String::new();
    if let Some(d) = docs_text.as_deref() {
        tip.push_str(d);
        tip.push('\n');
    }
    match &inst_src {
        Some(Source::Overridden) => tip.push_str(
            "Overridden in this instance: it differs from the prefab. The reset arrow goes back to the prefab's value.\n",
        ),
        Some(Source::Inherited(_)) => tip.push_str("Inherited from the prefab.\n"),
        _ => {}
    }
    tip.push_str(&raw);
    let docs = Some(tip.as_str());
    let make = |kind: FieldKind, base: Option<Value>| SceneField {
        id: cx.id.clone(),
        comp: cx.comp.clone(),
        path: path.to_vec(),
        kind,
        sub: sub.clone(),
        base,
        revert_to: revert_to.clone(),
        param: cx.param.clone(),
    };
    let row = |c: &mut Commands| {
        let slot = spawn_property_row(
            c,
            theme,
            parent,
            row_id.clone(),
            &label,
            Pillar::Tools,
            docs,
            init.clone(),
        )
        .1;
        if mixed.is_some() {
            mixed_overlay(c, theme, slot);
        }
        slot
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
                    nested(outer, &sf.name),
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
            // a handle is an asset field; so is a string that names an asset of the project
            // (a game's own type, known only by its values: `icon: "textures/ship.png"`)
            let guessed = match &f.ty {
                Ty::Handle { asset } => Some(asset.clone()),
                _ => asset_type_of(text).map(str::to_string),
            };
            if let Some(asset) = guessed {
                // the reference field: picture, name, type, picker, clear, click and drop (I6)
                let n = crate::refs::spawn(
                    c,
                    theme,
                    slot,
                    &row_id,
                    crate::refs::RefKind::Asset(asset),
                    eff,
                );
                c.entity(n).insert(make(FieldKind::Asset, eff.cloned()));
            } else {
                let n = spawn_notes_field(c, theme, slot, format!("{row_id}.value"), text, 1.0);
                c.entity(n).insert(make(FieldKind::Str, eff.cloned()));
            }
        }
        Ty::Entity => {
            let slot = row(c);
            let n = crate::refs::spawn(c, theme, slot, &row_id, crate::refs::RefKind::Entity, eff);
            c.entity(n).insert(make(FieldKind::Entity, eff.cloned()));
        }
        // A newtype (`DynamicMaterial3d(Handle<..>)`, written as the bare value): the control of
        // what it wraps, on the same value, not the RON text with its quotes (I6).
        Ty::Tuple { items, .. } if items.len() == 1 && !matches!(eff, Some(Value::Tuple(_, _))) => {
            let item = FieldTy {
                name: f.name.clone(),
                ty: items[0].clone(),
                docs: f.docs.clone(),
                range: f.range,
            };
            field(c, theme, parent, cx, path, &item, outer, sub, depth);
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
                                format!("{} value {}", variant.name, i + 1)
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
pub(crate) fn edit(
    studio: &Studio,
    f: &SceneField,
    leaf: Value,
    gesture: Option<bool>,
    out: &mut MessageWriter<StudioCommand>,
) {
    // a running entity: the control writes the game, not a document (PM1)
    if let Some(entity) = crate::live_value::live_entity(&f.id) {
        out.write(StudioCommand::Live(LiveCmd::SetField {
            entity,
            comp: f.comp.clone(),
            field: crate::live_value::brp_path(&f.path),
            path: f.path.clone(),
            value: if f.sub.is_none() {
                crate::live_value::leaf_json(&f.kind, &leaf)
            } else {
                None
            },
            ron: leaf.to_ron(),
        }));
        return;
    }
    let value = match &f.sub {
        None => leaf,
        Some(sub) => {
            // The value as the file has it now, else as it was when the control was built.
            let now = if f.id == DATA_ID {
                studio.data_value(&f.path)
            } else {
                studio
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
            }
            .or_else(|| f.base.clone());
            let Some(mut whole) = now else { return };
            if !put(&mut whole, sub, leaf) {
                return;
            }
            whole
        }
    };
    // Several entities selected: the edit goes to all of them, as one step (D1).
    if f.param.is_none()
        && f.id != DATA_ID
        && studio.scene.selection.len() > 1
        && studio.scene.selection.contains(&f.id)
        && let Some(cmd) = many(studio, f, &value, gesture)
    {
        out.write(StudioCommand::Scene(cmd));
        return;
    }
    // Setting what the prefab already says is not an override: it takes the override back.
    let back = f.revert_to.as_ref() == Some(&value) && gesture != Some(false);
    if f.id == DATA_ID {
        out.write(StudioCommand::Data(if back {
            DataCmd::Revert(f.path.clone())
        } else {
            DataCmd::SetField {
                path: f.path.clone(),
                value,
                gesture,
            }
        }));
        return;
    }
    if let Some(name) = &f.param {
        out.write(StudioCommand::Scene(if back {
            SceneCmd::Revert {
                id: f.id.clone(),
                what: Revert::Param(name.clone()),
            }
        } else {
            SceneCmd::SetParam {
                id: f.id.clone(),
                name: name.clone(),
                value,
                gesture,
            }
        }));
        return;
    }
    if back {
        out.write(StudioCommand::Scene(SceneCmd::Revert {
            id: f.id.clone(),
            what: Revert::Field {
                comp: f.comp.clone(),
                field: f.path.clone(),
            },
        }));
        return;
    }
    out.write(StudioCommand::Scene(SceneCmd::SetField {
        id: f.id.clone(),
        ty: f.comp.clone(),
        path: f.path.clone(),
        value,
        gesture,
    }));
}

/// The multi-edit of a field: the primary gets `value`; the others get it too when typed, or the
/// same *change* when scrubbed (so a nudge keeps their differences).
fn many(studio: &Studio, f: &SceneField, value: &Value, gesture: Option<bool>) -> Option<SceneCmd> {
    let scene = studio.scene.scene.as_ref()?;
    let cur = |id: &str| -> Option<Value> {
        scene
            .get(id)?
            .component(&f.comp)?
            .value
            .at(&f.path)
            .cloned()
    };
    let old = cur(&f.id).or_else(|| f.base.clone());
    let mut edits = Vec::new();
    for id in &studio.scene.selection {
        let Some(e) = scene.get(id) else { continue };
        if e.component(&f.comp).is_none() {
            continue;
        }
        let v = if *id == f.id {
            value.clone()
        } else {
            merge(old.as_ref(), value, cur(id).as_ref(), gesture.is_some())
        };
        edits.push((id.clone(), v));
    }
    let field = f.path.last().map_or(f.comp.as_str(), String::as_str);
    let label = format!(
        "Set {} on {} entities",
        field.replace('_', " "),
        edits.len()
    );
    Some(SceneCmd::SetFieldMany {
        ty: f.comp.clone(),
        path: f.path.clone(),
        edits,
        gesture,
        label,
    })
}

/// What another entity gets when the primary's `old` became `new`: per number, the same change
/// when `scrub` and its own value was different, else the new value; the axes that did not
/// change keep what the entity had.
fn merge(old: Option<&Value>, new: &Value, mine: Option<&Value>, scrub: bool) -> Value {
    let (Some(old), Some(mine)) = (old, mine) else {
        return new.clone();
    };
    match (old, new, mine) {
        (Value::Tuple(_, o), Value::Tuple(tag, n), Value::Tuple(_, m))
            if o.len() == n.len() && n.len() == m.len() =>
        {
            Value::Tuple(
                tag.clone(),
                (0..n.len())
                    .map(|i| axis_of(&o[i], &n[i], &m[i], scrub))
                    .collect(),
            )
        }
        (o, n, m) => axis_of(o, n, m, scrub),
    }
}

/// [`merge`] for one number; any other kind of value is just replaced.
fn axis_of(o: &Value, n: &Value, m: &Value, scrub: bool) -> Value {
    match (o.as_f64(), n.as_f64(), m.as_f64()) {
        (Some(o), Some(nv), Some(m)) => {
            let x = if (nv - o).abs() < 1e-9 {
                m
            } else if scrub && (m - o).abs() > 1e-9 {
                m + (nv - o)
            } else {
                nv
            };
            if matches!(n, Value::Int(_)) {
                Value::Int(x.round() as i64)
            } else {
                Value::Float((x * 1000.0).round() / 1000.0)
            }
        }
        _ => n.clone(),
    }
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
        FieldKind::Enabled => {
            let sel = &studio.scene.selection;
            let ids = if sel.contains(&f.id) {
                sel.clone()
            } else {
                vec![f.id.clone()]
            };
            out.write(StudioCommand::Scene(SceneCmd::SetEnabled {
                ids,
                enabled: ev.value,
            }));
        }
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

/// The Apply menu: one entry per link of the chain below the instance, top-most first. `comp` is
/// the component whose overrides move (`None`: all of them).
pub fn apply_menu(world: &World) -> Vec<MenuItem> {
    let Some(v) = view(world) else {
        return Vec::new();
    };
    let Some(i) = v.inst else { return Vec::new() };
    // The chain is base-most first; the instance's own scene is not in it (it is the instance's).
    i.chain
        .iter()
        .enumerate()
        .rev()
        .map(|(n, l)| {
            let role = if n == 0 { "prefab" } else { "variant" };
            MenuEntry::new(l.path.clone(), format!("{} ({role})", link_name(l))).into()
        })
        .collect()
}

/// The `⋮` menu of a component section: Reset, Revert, Copy, Paste values, Remove.
pub fn component_menu(world: &mut World, key: &str) -> Vec<MenuItem> {
    let Some(v) = view(world) else {
        return Vec::new();
    };
    let comp = v.comps.iter().find(|c| c.key == key);
    let clip = crate::clip::read(world);
    let paste_ok = crate::scene_model::parse_component_clip(&clip)
        .is_some_and(|(t, _)| prism_scene::sdm::same_type(&t, key));
    let mut items: Vec<MenuItem> = Vec::new();
    let mut reset = MenuEntry::new("reset", "Reset").icon(Icon::Reset);
    if comp.is_none_or(|c| c.default.is_none()) {
        reset = reset.disabled();
    }
    items.push(reset.into());
    if comp.is_some_and(|c| c.instance && c.overridden()) {
        items.push(MenuEntry::new("revert", "Revert to prefab").into());
    }
    if world
        .resource::<Studio>()
        .scripts
        .behaviour(key)
        .is_some_and(|b| b.file.is_some())
    {
        items.push(
            MenuEntry::new("edit_script", "Edit script")
                .icon(Icon::File)
                .into(),
        );
    }
    items.push(MenuItem::Separator);
    items.push(
        MenuEntry::new("copy", "Copy component")
            .icon(Icon::Copy)
            .into(),
    );
    let mut paste = MenuEntry::new("paste", "Paste component values").icon(Icon::Paste);
    if !paste_ok {
        paste = paste.disabled();
    }
    items.push(paste.into());
    items.push(MenuItem::Separator);
    let mut rm = MenuEntry::new("remove", "Remove component").icon(Icon::Trash);
    if prism_scene::sdm::same_type(key, "Transform") {
        rm = rm.disabled();
    }
    items.push(rm.into());
    items
}

/// The `⋮` menu of the entity header.
pub fn entity_menu(world: &mut World) -> Vec<MenuItem> {
    let clip = crate::clip::read(world);
    let paste_ok = crate::scene_model::parse_component_clip(&clip).is_some();
    let mut paste = MenuEntry::new("paste", "Paste component").icon(Icon::Paste);
    if !paste_ok {
        paste = paste.disabled();
    }
    vec![
        MenuEntry::new("duplicate", "Duplicate")
            .shortcut("\u{2318}D")
            .into(),
        MenuEntry::new("delete", "Delete").icon(Icon::Trash).into(),
        MenuEntry::new("make_prefab", "Make prefab from selection")
            .icon(Icon::Group)
            .into(),
        MenuItem::Separator,
        paste.into(),
        MenuEntry::new("copy_id", "Copy id").icon(Icon::Copy).into(),
    ]
}

/// What a choice of the component menu does (`key` is the component).
pub fn component_choice(world: &mut World, key: &str, choice: &str) {
    let Some(v) = view(world) else { return };
    let ids = world.resource::<Studio>().scene.selection.clone();
    let Some(comp) = v.comps.iter().find(|c| c.key == key) else {
        return;
    };
    let short = comp.short.clone();
    if choice == "edit_script" {
        let studio = world.resource::<Studio>();
        let site = studio.scripts.behaviour(key).and_then(|b| {
            let file = b.file.as_ref()?;
            let root = studio.session()?.project().root().to_path_buf();
            Some((
                file.strip_prefix(&root)
                    .ok()?
                    .to_string_lossy()
                    .into_owned(),
                b.line,
            ))
        });
        if let Some((rel, line)) = site {
            world.write_message(StudioCommand::OpenDocument {
                rel,
                line: Some(line),
            });
        }
        return;
    }
    let cmd = match choice {
        "reset" => comp.default.clone().map(|value| SceneCmd::SetComponent {
            ids,
            ty: key.to_string(),
            value,
            label: format!("Reset {short}"),
        }),
        "revert" => Some(SceneCmd::Revert {
            id: v
                .inst
                .as_ref()
                .map_or_else(|| v.id.clone(), |i| i.host_id(&v.id)),
            what: Revert::Component(key.to_string()),
        }),
        "copy" => {
            crate::clip::write(world, &crate::scene_model::component_clip(key, &comp.value));
            None
        }
        "paste" => Some(SceneCmd::Paste {
            ty: Some(key.to_string()),
            text: crate::clip::read(world),
        }),
        "remove" => Some(SceneCmd::RemoveComponents {
            ids,
            ty: key.to_string(),
        }),
        _ => None,
    };
    if let Some(c) = cmd {
        world.write_message(StudioCommand::Scene(c));
    }
}

/// What a choice of the entity menu does.
pub fn entity_choice(world: &mut World, choice: &str) {
    let cmd = match choice {
        "duplicate" => Some(SceneCmd::Duplicate),
        "delete" => Some(SceneCmd::Delete),
        "make_prefab" => Some(SceneCmd::MakePrefab),
        "paste" => Some(SceneCmd::Paste {
            ty: None,
            text: crate::clip::read(world),
        }),
        "copy_id" => {
            if let Some(id) = world
                .resource::<Studio>()
                .scene
                .primary()
                .map(str::to_string)
            {
                crate::clip::write(world, &id);
            }
            None
        }
        _ => None,
    };
    if let Some(c) = cmd {
        world.write_message(StudioCommand::Scene(c));
    }
}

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

/// Opens `items` under `target` with the menu's **right edge** on the target's right edge, at least
/// `width` wide: the menus of a control at the right of an area stay inside it instead of drawing
/// over the neighbour (UX1b).
pub fn open_below_end(
    world: &mut World,
    target: Entity,
    items: Vec<MenuItem>,
    search: bool,
    width: f32,
) {
    let rect = {
        let (Some(c), Some(t)) = (
            world.get::<ComputedNode>(target),
            world.get::<UiGlobalTransform>(target),
        ) else {
            return;
        };
        screen_rect(c, t)
    };
    let width = width.max(rect.width());
    let anchor = Rect::new(rect.max.x - width, rect.min.y, rect.max.x, rect.max.y);
    open_menu(
        world,
        target,
        MenuSpec {
            items: Arc::new(items),
            search,
        },
        MenuOrigin::Below(anchor),
        None,
    );
}

/// The components added lately, newest first (a session's memory: the picker lists them on top).
#[derive(Resource, Default, Debug)]
pub struct AddRecents(pub Vec<String>);

/// The category a component shows under in the Add picker: the crate's module path mapped by a
/// table (`bevy_light::point_light` is Lighting), never the crate's own name for what the Studio
/// knows (D1).
pub fn category_of(path: &str) -> String {
    const TABLE: [(&str, &str); 22] = [
        ("bevy_light", "Lighting"),
        ("bevy_pbr::light", "Lighting"),
        ("bevy_pbr", "Rendering"),
        ("bevy_camera", "Rendering"),
        ("bevy_render", "Rendering"),
        ("bevy_mesh", "Rendering"),
        ("bevy_core_pipeline", "Rendering"),
        ("bevy_post_process", "Rendering"),
        ("bevy_anti_alias", "Rendering"),
        ("bevy_sprite", "Rendering"),
        ("bevy_transform", "Transform"),
        ("bevy_ecs", "Transform"),
        ("bevy_audio", "Audio"),
        ("bevy_ui", "UI"),
        ("bevy_text", "UI"),
        ("bevy_animation", "Animation"),
        ("bevy_input", "Input"),
        ("bevy_gizmos", "Debug"),
        ("avian", "Physics"),
        ("bevy_rapier", "Physics"),
        ("prism_", "Prism"),
        ("bevy_scene", "Scenes"),
    ];
    TABLE
        .iter()
        .find(|(prefix, _)| path.starts_with(prefix))
        .map_or_else(
            || path.split("::").next().unwrap_or("Other").to_string(),
            |(_, c)| (*c).to_string(),
        )
}

/// One row of the Add picker.
#[derive(Clone, Debug)]
pub struct AddEntry {
    /// The type path (the id of the menu entry).
    pub path: String,
    /// The short name.
    pub short: String,
    /// The first line of the doc comment.
    pub doc: Option<String>,
    /// The category it is listed under.
    pub category: String,
    /// What it starts with.
    pub value: Value,
}

/// The game's component types as its last build described them (`.prism/schema/types.ron`, see
/// [`prism_scene::game_types`]); read again when the file changes.
fn game_schema(studio: &Studio) -> Option<Arc<GameTypes>> {
    type Read = (PathBuf, SystemTime, Option<Arc<GameTypes>>);
    static LAST: Mutex<Option<Read>> = Mutex::new(None);
    let path = studio
        .session()?
        .project()
        .schema_dir()
        .join(prism_studio_core::pkg::rebuild::GAME_TYPES_FILE);
    let at = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, t, types)) = &*last
        && *p == path
        && *t == at
    {
        return types.clone();
    }
    let types = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| match GameTypes::parse(&t) {
            Ok(types) => Some(Arc::new(types)),
            Err(e) => {
                warn!("{}: {e}", path.display());
                None
            }
        });
    *last = Some((path, at, types.clone()));
    types
}

/// The game's own component types the Studio can name without linking the game: what a scene of
/// the project keeps as written (a type the registry lacks), and what a schema dump in
/// `.prism/schema/*.json` (BRP's `registry.schema`, `PRISM_DUMP_SCHEMA`) lists. `(path, crate)`.
pub fn game_types(world: &World) -> Vec<(String, String)> {
    let studio = world.resource::<Studio>();
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, ty) in &studio.scene.spawn.foreign {
        let krate = ty.split("::").next().filter(|_| ty.contains("::"));
        out.push((ty.clone(), krate.unwrap_or("game").to_string()));
    }
    if let Some(s) = studio.session()
        && let Ok(dir) = std::fs::read_dir(s.project().schema_dir())
    {
        // the crates of the project's runtime packages (K3) are the game's, whatever they are
        // called (`prism_tween_extras` starts like Prism's own)
        let package_crates: Vec<String> =
            prism_studio_core::pkg::native::native_packages(s.project().packages())
                .map(|v| v.into_iter().map(|p| p.crate_name).collect())
                .unwrap_or_default();
        for f in dir.flatten() {
            let path = f.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            let defs = json.get("$defs").unwrap_or(&json);
            let Some(map) = defs.as_object() else {
                continue;
            };
            for (key, def) in map {
                let is_component = def
                    .get("reflectTypes")
                    .and_then(|r| r.as_array())
                    .is_some_and(|r| r.iter().any(|t| t == "Component"));
                let krate = def
                    .get("crateName")
                    .and_then(|c| c.as_str())
                    .unwrap_or_default();
                if is_component
                    && !krate.is_empty()
                    && ((!krate.starts_with("bevy_") && !krate.starts_with("prism_"))
                        || package_crates.iter().any(|c| c == krate))
                {
                    let ty = def
                        .get("typePath")
                        .and_then(|t| t.as_str())
                        .unwrap_or(key)
                        .to_string();
                    out.push((ty, krate.to_string()));
                }
            }
        }
    }
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// Everything the Add picker offers: the registry's components with a `Default`, the Studio's
/// adapters and the game's types, each with its category.
pub fn picker_entries(world: &World) -> Vec<AddEntry> {
    let mut out: Vec<AddEntry> = addable(world, &[])
        .into_iter()
        .map(|(info, value)| AddEntry {
            category: if info.category == "studio" {
                "Studio".to_string()
            } else {
                category_of(&info.path)
            },
            doc: info
                .docs
                .as_deref()
                .and_then(|d| d.lines().next())
                .map(str::to_string),
            short: info.short,
            path: info.path,
            value,
        })
        .collect();
    // The behaviours of the project's scripts (S11): their exports are Details' fields.
    for b in &world.resource::<Studio>().scripts.table.behaviours {
        out.push(AddEntry {
            short: b.short.clone(),
            category: "Scripts".to_string(),
            doc: (!b.doc.is_empty()).then(|| b.doc.clone()),
            value: Value::Struct(None, Vec::new()),
            path: b.name.clone(),
        });
    }
    let registry = world.resource::<AppTypeRegistry>().read();
    // a runtime package may name the category of its crate's components (`[rust] category`)
    let categories: Vec<(String, String)> = world
        .resource::<Studio>()
        .session()
        .and_then(|s| prism_studio_core::pkg::native::native_packages(s.project().packages()).ok())
        .map(|v| {
            v.into_iter()
                .filter_map(|p| p.category.map(|c| (p.crate_name, c)))
                .collect()
        })
        .unwrap_or_default();
    let game = game_types(world);
    let schema = game_schema(world.resource::<Studio>());
    // a component of a package that names its category is written without its path in the scenes
    // that use it (the Studio does not know the type): the schema's entry is the one to list
    let packaged: Vec<String> = game
        .iter()
        .filter(|(p, k)| p.contains("::") && categories.iter().any(|(c, _)| c == k))
        .map(|(p, _)| p.rsplit("::").next().unwrap_or(p).to_string())
        .collect();
    for (path, krate) in game {
        if !path.contains("::") && packaged.contains(&path) {
            continue;
        }
        if out
            .iter()
            .any(|e| prism_scene::sdm::same_type(&e.path, &path))
            || find_type(&registry, &path).is_ok()
        {
            continue;
        }
        let known = schema.as_ref().and_then(|g| g.get(&path));
        out.push(AddEntry {
            short: path.rsplit("::").next().unwrap_or(&path).to_string(),
            category: categories
                .iter()
                .find(|(c, _)| *c == krate)
                .map_or_else(|| format!("Game ({krate})"), |(_, c)| c.clone()),
            doc: known
                .and_then(|t| t.info.docs.as_deref())
                .and_then(|d| d.lines().next())
                .map(str::to_string),
            // a type with no `Default` needs every field in the file
            value: known
                .filter(|t| !t.info.has_default)
                .map_or_else(|| Value::Struct(None, Vec::new()), |t| every_field(&t.ty)),
            path,
        });
    }
    out
}

/// What an entry of the Add menu adds: its type path and starting value.
pub fn add_choice(world: &World, path: &str) -> Option<(String, Value)> {
    picker_entries(world)
        .into_iter()
        .find(|e| e.path == path)
        .map(|e| (e.path, e.value))
}

/// Remembers `ty` as the latest added component.
pub fn remember_add(world: &mut World, ty: &str) {
    let mut r = world.get_resource_or_insert_with(AddRecents::default);
    r.0.retain(|t| t != ty);
    r.0.insert(0, ty.to_string());
    r.0.truncate(6);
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
    fn multi_edit_keeps_differences_when_scrubbed_and_sets_when_typed() {
        let f = Value::Float;
        // the primary 1200 -> 1300: a lamp at 1500 follows by +100 when scrubbed, is set when typed
        assert_eq!(
            merge(Some(&f(1200.0)), &f(1300.0), Some(&f(1500.0)), true),
            f(1600.0)
        );
        assert_eq!(
            merge(Some(&f(1200.0)), &f(1300.0), Some(&f(1500.0)), false),
            f(1300.0)
        );
        // one that was equal just takes the new value
        assert_eq!(
            merge(Some(&f(1200.0)), &f(1300.0), Some(&f(1200.0)), true),
            f(1300.0)
        );
        // a vector: only the axes that changed are touched
        let v = |x: f64, y: f64| Value::Tuple(None, vec![f(x), f(y)]);
        assert_eq!(
            merge(Some(&v(0.0, 1.0)), &v(5.0, 1.0), Some(&v(9.0, 7.0)), false),
            v(5.0, 7.0)
        );
        assert_eq!(
            merge(Some(&v(0.0, 1.0)), &v(5.0, 1.0), Some(&v(9.0, 7.0)), true),
            v(14.0, 7.0)
        );
        // whole numbers stay whole
        assert_eq!(
            merge(
                Some(&Value::Int(1)),
                &Value::Int(4),
                Some(&Value::Int(10)),
                true
            ),
            Value::Int(13)
        );
    }

    #[test]
    fn an_asset_field_takes_the_kinds_that_fit_its_type() {
        assert!(kind_fits("Image", "Texture") && !kind_fits("Image", "Audio"));
        assert!(kind_fits("Mesh", "Model") && kind_fits("AudioSource", "Audio"));
        assert!(kind_fits("StandardMaterial", "Material"));
        // a type the table does not know takes anything
        assert!(kind_fits("Whatever", "Script"));
        assert_eq!(asset_type_of("textures/ship.png"), Some("Image"));
        assert_eq!(asset_type_of("m/pedestal.mat.ron"), Some("Material"));
        assert_eq!(asset_type_of("models/a.glb#Scene0"), Some("Scene"));
        assert_eq!(asset_type_of("hello world.png"), None);
        assert_eq!(asset_type_of("Ship"), None);
        assert_eq!(asset_type_of(".png"), None);
    }

    #[test]
    fn components_are_grouped_by_a_category_table() {
        assert_eq!(
            category_of("bevy_light::point_light::PointLight"),
            "Lighting"
        );
        assert_eq!(category_of("bevy_camera::camera::Camera3d"), "Rendering");
        assert_eq!(
            category_of("bevy_transform::components::Transform"),
            "Transform"
        );
        assert_eq!(category_of("volley::Ship"), "volley");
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
