//! What the visual UI editor does to a `.ui.ron` **document** (U2), with no window.
//!
//! A UI document is a scene of UI nodes (`prism_scene::ui`), so everything here is a few edits of its
//! lossless text through [`Document`], each one **one undo step**, each one touching only the lines it
//! changes (a comment, a class and a field the editor did not touch stay as they are). The canvas, the
//! panels and the checks only call these functions.
//!
//! | | |
//! |---|---|
//! | [`add_widget`], [`add_prefab`] | the widget palette: a widget (or a UI prefab) under a parent, at a place among its siblings |
//! | [`set_local`], [`reset_local`] | a widget's own value of a component field, and taking it back (the class shows again) |
//! | [`origin`], [`effective`] | where a layout value comes from: the widget itself, a class, or nothing |
//! | [`set_classes`], [`edit_class`], [`edit_token`] | the style picker and the style editor (edits of the `.style.ron`, line by line) |
//! | [`Size`], [`Edges`] | the size modes and the four-sided values the layout controls edit |
//! | [`read_controller`], [`add_method_stub`] | the root controller, its methods and fields, and the stub a missing method gets |
//! | [`SampleData`] | sample values for `{score}` bindings, so the canvas can show what a text will say |
//! | [`Canvas`], [`PRESETS`], [`resize`], [`hit_test`] | the canvas geometry: presets, zoom and pan, handles, picking |

use std::path::PathBuf;

use prism_doc::Seg;
use prism_scene::format;
use prism_scene::sdm::{Instance, SceneEntity};
use prism_scene::ui::{self, Builder, Shown, StyleSheet, Template, WidgetKind};
pub use prism_scene::ui::{Sizing, Track};
use prism_scene::{Scene, Value};

use crate::document::Document;
use crate::kind::kinds;
use crate::scene::{self, Place, SceneOpError};

type Result<T> = std::result::Result<T, SceneOpError>;

/// Whether the document is a UI document (`.ui.ron`).
pub fn is_ui(doc: &Document) -> bool {
    doc.kind() == Some(&kinds::UI)
}

/// Whether the document is a style sheet (`.style.ron`).
pub fn is_style(doc: &Document) -> bool {
    doc.kind() == Some(&kinds::STYLE)
}

// ---- the palette ------------------------------------------------------------------------------

/// The widgets of the palette, in order (the kinds of `prism_scene::ui`).
pub const PALETTE: [WidgetKind; 10] = WidgetKind::ALL;

/// What a new widget of `kind` starts as: the same scene the builder (and so the Gobo functions)
/// make, with a size and a colour where a widget would be invisible without them.
pub fn template(kind: WidgetKind) -> Scene {
    let (content, props) = match kind {
        WidgetKind::Panel => (
            "",
            "width: 160; height: 100; padding: 8; background: #2a2f4a",
        ),
        WidgetKind::Text => ("Text", ""),
        WidgetKind::Button => ("Button", "padding: [8, 16]; background: #3b57c4"),
        WidgetKind::Image => ("", "width: 64; height: 64"),
        WidgetKind::Slider => (
            "",
            "width: 200; height: 16; background: #2a2f4a; value: 0.5",
        ),
        WidgetKind::Toggle => (
            "Toggle",
            "width: 120; height: 28; padding: 6; background: #2a2f4a",
        ),
        WidgetKind::Progress => (
            "",
            "width: 200; height: 12; background: #2a2f4a; value: 0.5",
        ),
        WidgetKind::List => (
            "Item 1\nItem 2\nItem 3",
            "direction: column; gap: 4; padding: 8; background: #2a2f4a",
        ),
        WidgetKind::TextInput => (
            "",
            "width: 200; height: 30; padding: 6; background: #2a2f4a; placeholder: type here",
        ),
        WidgetKind::Scroll => (
            "",
            "width: 200; height: 120; direction: column; background: #2a2f4a",
        ),
    };
    let mut b = Builder::new();
    let h = b
        .add(kind, content, props, &[])
        .expect("the palette's props are valid");
    b.scene(h, kind.name())
}

/// The id a new widget of `kind` starts from (`button`, then `button2`..).
fn base_id(kind: WidgetKind) -> String {
    kind.name().to_lowercase()
}

/// Writes the entities of `tpl` (its first entity is the top one, put under `parent`) into the document
/// with fresh ids, at `place` among the siblings. Returns the id of the top entity.
fn insert_tree(
    doc: &mut Document,
    label: &str,
    tpl: &Scene,
    base: &str,
    parent: Option<&str>,
    place: Place,
) -> Result<String> {
    let current = scene::read(doc)?;
    if let Some(p) = parent {
        scene::entity_of(&current, p)?;
    }
    let top_old = tpl.entities[0].id.clone();
    let top = current.unique_id(base);
    let mut texts = Vec::new();
    for e in &tpl.entities {
        let mut e = e.clone();
        let rename = |id: &str| -> String {
            match id.strip_prefix(&top_old) {
                Some(rest) => format!("{top}{rest}"),
                None => id.to_string(),
            }
        };
        let was_top = e.id == top_old;
        e.id = rename(&e.id);
        e.parent = if was_top {
            parent.map(String::from)
        } else {
            e.parent.as_deref().map(rename)
        };
        texts.push(format::entity_text(&e, 8));
    }
    doc.group(label, |d| {
        for t in &texts {
            d.push_item(&scene::entities(), t)?;
        }
        // placing it among its siblings is part of the same step
        if !matches!(place, Place::Keep | Place::Last) {
            scene::reparent(d, &top, parent, place)?;
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(top)
}

/// Adds a widget of `kind` under `parent` (`None`: at the root), at `place`. Returns its id.
pub fn add_widget(
    doc: &mut Document,
    kind: WidgetKind,
    parent: Option<&str>,
    place: Place,
) -> Result<String> {
    let tpl = template(kind);
    insert_tree(
        doc,
        &format!("Add {}", kind.name()),
        &tpl,
        &base_id(kind),
        parent,
        place,
    )
}

/// Adds an instance of the UI prefab `of` (a project path) under `parent`, at `place`.
pub fn add_prefab(
    doc: &mut Document,
    of: &str,
    parent: Option<&str>,
    place: Place,
) -> Result<String> {
    let stem = of
        .rsplit('/')
        .next()
        .unwrap_or(of)
        .trim_end_matches(".ui.ron")
        .to_string();
    let tpl = Scene {
        entities: vec![SceneEntity {
            id: stem.clone(),
            name: stem.clone(),
            parent: None,
            locked: false,
            components: Vec::new(),
            instance: Some(Instance::new(of)),
        }],
        ..Scene::default()
    };
    insert_tree(doc, &format!("Add {stem}"), &tpl, &stem, parent, place)
}

/// Whether the text of a `.ui.ron` is a prefab (a widget to reuse), not a screen.
pub fn is_prefab_text(text: &str) -> bool {
    format::read(text).is_ok_and(|s| s.role == prism_scene::sdm::Role::Prefab)
}

// ---- local values and where a value comes from -------------------------------------------------

/// Sets the field `path` of component `comp` of widget `id` to `value`, adding the component when the
/// widget has none (a widget a class styles has no `Node` of its own). `gesture`: `Some(is_final)`
/// while a handle or a slider is dragged, so the whole drag is one undo step.
pub fn set_local(
    doc: &mut Document,
    id: &str,
    comp: &str,
    path: &[&str],
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    let current = scene::read(doc)?;
    let e = scene::entity_of(&current, id)?;
    let path: Vec<String> = path.iter().map(|s| s.to_string()).collect();
    if scene::component_key(e, comp).is_some() {
        return scene::set_field(doc, id, comp, &path, value, gesture);
    }
    // The widget has no such component: it is added with the field in it (one edit, so one step).
    let mut v = value.clone();
    for f in path.iter().rev() {
        v = Value::Struct(None, vec![(f.clone(), v)]);
    }
    let has_map = doc
        .ron()
        .is_some_and(|r| r.contains(&scene::components_path(id)));
    if !has_map {
        return scene::add_component(doc, id, comp, &v);
    }
    let full = path
        .iter()
        .fold(scene::components_path(id).join(Seg::key(comp)), |p, f| {
            p.join(Seg::key(f))
        });
    match gesture {
        Some(is_final) => doc.set_entry_gesture(
            &scene::components_path(id),
            comp,
            &v.to_ron(),
            &full,
            is_final,
        )?,
        None => doc.set_entry(&scene::components_path(id), comp, &v.to_ron())?,
    }
    Ok(())
}

/// Takes the widget's own value of `comp.path` away (the class's value shows again). A component left
/// with no fields goes too. One undo step. `Ok(false)`: the widget did not set it.
pub fn reset_local(doc: &mut Document, id: &str, comp: &str, path: &[&str]) -> Result<bool> {
    let current = scene::read(doc)?;
    let e = scene::entity_of(&current, id)?;
    let Some(key) = scene::component_key(e, comp) else {
        return Ok(false);
    };
    let value = &e.component(comp).expect("found").value;
    let path: Vec<String> = path.iter().map(|s| s.to_string()).collect();
    if path.is_empty() {
        let label = format!("Remove {comp} of {}", e.name);
        let comp_path = scene::components_path(id).join(Seg::key(&key));
        doc.group(&label, |d| d.remove(&comp_path))?;
        return Ok(true);
    }
    if value.at(&path).is_none() {
        return Ok(false);
    }
    let only = matches!(value, Value::Struct(_, f) if f.len() == 1 && path.len() == 1);
    let label = format!("Reset {} of {}", path.join("."), e.name);
    let comp_path = scene::components_path(id).join(Seg::key(&key));
    doc.group(&label, |d| {
        if only {
            d.remove(&comp_path)
        } else {
            let p = path
                .iter()
                .fold(comp_path.clone(), |p, f| p.join(Seg::key(f)));
            d.remove(&p)
        }
    })?;
    Ok(true)
}

/// Where a component field's value comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The widget sets it itself (a local override).
    Local,
    /// A style class gives it.
    Class(String),
    /// Neither: the component's default.
    Default,
}

/// Where `comp.field` of widget `id` of `resolved` gets its value, given the style `sheets`.
pub fn origin(
    resolved: &Scene,
    sheets: &[&StyleSheet],
    id: &str,
    comp: &str,
    field: &str,
) -> Origin {
    let Some(e) = resolved.get(id) else {
        return Origin::Default;
    };
    if e.component(comp)
        .is_some_and(|c| c.value.at(&[field]).is_some())
    {
        return Origin::Local;
    }
    match ui::class_origin(sheets, &ui::class_names_of(e), comp, field) {
        Some(c) => Origin::Class(c),
        None => Origin::Default,
    }
}

/// The scene as the game draws it: the classes applied over what each widget sets itself.
pub fn styled(resolved: &Scene, sheets: &[&StyleSheet]) -> (Scene, Vec<String>) {
    let mut s = resolved.clone();
    let problems = ui::apply_styles(&mut s, sheets);
    (s, problems)
}

/// The value of `comp.field` of `id` in a [`styled`] scene.
pub fn effective<'a>(styled: &'a Scene, id: &str, comp: &str, field: &str) -> Option<&'a Value> {
    styled.get(id)?.component(comp)?.value.at(&[field])
}

/// Sets the classes of widget `id` (`class: "a b"` of its `UiWidget`; none removes the field). One undo
/// step.
pub fn set_classes(doc: &mut Document, id: &str, classes: &[String]) -> Result<()> {
    let current = scene::read(doc)?;
    let e = scene::entity_of(&current, id)?;
    let had = e
        .component(ui::UI_WIDGET)
        .and_then(|c| c.value.at(&["class"]))
        .is_some();
    if classes.is_empty() {
        if had {
            let label = format!("Remove the classes of {}", e.name);
            let key = scene::component_key(e, ui::UI_WIDGET).expect("had");
            doc.group(&label, |d| {
                d.remove(
                    &scene::components_path(id)
                        .join(Seg::key(key))
                        .join(Seg::key("class")),
                )
            })?;
        }
        return Ok(());
    }
    let text = classes.join(" ");
    if e.component(ui::UI_WIDGET).is_none() {
        // not a widget yet: it becomes one
        let kind = ui::kind_of(e);
        let v = Value::Struct(
            None,
            vec![
                ("kind".into(), Value::Ident(kind.name().into())),
                ("class".into(), Value::Str(text)),
            ],
        );
        return scene::add_component(doc, id, ui::UI_WIDGET, &v);
    }
    scene::set_field(
        doc,
        id,
        ui::UI_WIDGET,
        &["class".into()],
        &Value::Str(text),
        None,
    )
}

/// The classes a widget names (its own `class:` field, not the implicit one of its kind).
pub fn classes_of(e: &SceneEntity) -> Vec<String> {
    e.component(ui::UI_WIDGET)
        .and_then(|c| c.value.at(&["class"]))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .split_whitespace()
        .map(String::from)
        .collect()
}

// ---- the style sheet ---------------------------------------------------------------------------

fn tokens_path() -> prism_doc::Path {
    prism_doc::Path::root().join(Seg::key("tokens"))
}

fn classes_path() -> prism_doc::Path {
    prism_doc::Path::root().join(Seg::key("classes"))
}

fn need_style(doc: &Document) -> Result<()> {
    if is_style(doc) {
        Ok(())
    } else {
        Err(SceneOpError::Refused(format!(
            "{} is not a style sheet",
            doc.rel()
        )))
    }
}

/// Sets a token of a style sheet (a new one is added at the end). One undo step.
pub fn edit_token(doc: &mut Document, name: &str, value: &Value) -> Result<()> {
    need_style(doc)?;
    doc.group(&format!("Set token {name}"), |d| {
        d.set_entry(&tokens_path(), name, &value.to_ron())
    })?;
    Ok(())
}

/// Removes a token. One undo step.
pub fn remove_token(doc: &mut Document, name: &str) -> Result<()> {
    need_style(doc)?;
    doc.group(&format!("Remove token {name}"), |d| {
        d.remove(&tokens_path().join(Seg::key(name)))
    })?;
    Ok(())
}

/// Sets one prop of a class (`prop` is `padding` or `hover.background`; a new class or prop is added).
/// One undo step; with `gesture` a drag is one step.
pub fn edit_class(
    doc: &mut Document,
    class: &str,
    prop: &str,
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    need_style(doc)?;
    let class_path = classes_path().join(Seg::key(class));
    let exists = doc.ron().is_some_and(|r| r.contains(&class_path));
    let ron = value.to_ron();
    doc.group(&format!("Set {class}.{prop}"), |d| {
        if !exists {
            let body = Value::Struct(None, vec![(prop.to_string(), value.clone())]);
            // `hover.background` of a class that does not exist yet
            let body = match prop.split_once('.') {
                Some((head, tail)) => Value::Struct(
                    None,
                    vec![(
                        head.to_string(),
                        Value::Struct(None, vec![(tail.to_string(), value.clone())]),
                    )],
                ),
                None => body,
            };
            return d.set_entry(&classes_path(), class, &body.to_ron());
        }
        let (head, tail) = match prop.split_once('.') {
            Some((h, t)) => (h, Some(t)),
            None => (prop, None),
        };
        let prop_path = class_path.join(Seg::key(head));
        let has = d.ron().is_some_and(|r| r.contains(&prop_path));
        match (tail, has) {
            (None, true) => match gesture {
                Some(f) => d.set_gesture(&prop_path, &ron, f),
                None => d.set(&prop_path, &ron),
            },
            (None, false) => d.set_entry(&class_path, head, &ron),
            (Some(t), true) => d.set_entry(&prop_path, t, &ron),
            (Some(t), false) => {
                let inner = Value::Struct(None, vec![(t.to_string(), value.clone())]);
                d.set_entry(&class_path, head, &inner.to_ron())
            }
        }
    })?;
    Ok(())
}

/// Removes a prop of a class (`hover.background` too). One undo step.
pub fn remove_class_prop(doc: &mut Document, class: &str, prop: &str) -> Result<()> {
    need_style(doc)?;
    let mut p = classes_path().join(Seg::key(class));
    for part in prop.split('.') {
        p = p.join(Seg::key(part));
    }
    doc.group(&format!("Remove {class}.{prop}"), |d| d.remove(&p))?;
    Ok(())
}

/// Adds an empty class. One undo step.
pub fn add_class(doc: &mut Document, class: &str) -> Result<()> {
    need_style(doc)?;
    doc.group(&format!("Add class {class}"), |d| {
        d.set_entry(&classes_path(), class, "()")
    })?;
    Ok(())
}

/// Removes a class. One undo step.
pub fn remove_class(doc: &mut Document, class: &str) -> Result<()> {
    need_style(doc)?;
    doc.group(&format!("Remove class {class}"), |d| {
        d.remove(&classes_path().join(Seg::key(class)))
    })?;
    Ok(())
}

/// The sheets that style a document: the ones its `settings: (styles: [..])` names, then every other
/// `.style.ron` of the project (`all`, in order), each once. The runtime applies the sheets its plugin
/// names plus the document's own; the editor shows what a game with all of them shows.
pub fn sheet_paths(scene: &Scene, all: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(items) = scene
        .settings
        .as_ref()
        .and_then(|s| s.at(&["styles"]))
        .and_then(Value::items)
    {
        for p in items.iter().filter_map(Value::as_str) {
            if !out.iter().any(|o| o == p) {
                out.push(p.to_string());
            }
        }
    }
    for p in all {
        if !out.iter().any(|o| o == p) {
            out.push(p.clone());
        }
    }
    out
}

// ---- sizes and edges ---------------------------------------------------------------------------

/// How a length is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeMode {
    /// `Auto`: the layout decides.
    Auto,
    /// Pixels.
    Px,
    /// A percentage of the parent.
    Percent,
    /// A share of the free space (`flex_grow`; a grid track's `fr`).
    Fr,
}

impl SizeMode {
    /// The modes the controls offer.
    pub const ALL: [SizeMode; 4] = [
        SizeMode::Auto,
        SizeMode::Px,
        SizeMode::Percent,
        SizeMode::Fr,
    ];

    /// The label on the mode's button.
    pub fn label(self) -> &'static str {
        match self {
            SizeMode::Auto => "auto",
            SizeMode::Px => "px",
            SizeMode::Percent => "%",
            SizeMode::Fr => "fr",
        }
    }
}

/// A length: a mode and a number (ignored by `Auto`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// How it is given.
    pub mode: SizeMode,
    /// The number.
    pub n: f32,
}

impl Size {
    /// `auto`.
    pub const AUTO: Size = Size {
        mode: SizeMode::Auto,
        n: 0.0,
    };

    /// Pixels.
    pub fn px(n: f32) -> Size {
        Size {
            mode: SizeMode::Px,
            n,
        }
    }

    /// Reads a Bevy `Val` (`Px(12.0)`, `Percent(50.0)`, `Auto`). Other units (`Vw`..) are not read:
    /// the controls do not offer them and the file keeps them until the user changes the value.
    pub fn from_val(v: &Value) -> Option<Size> {
        match v {
            Value::Ident(i) if i == "Auto" => Some(Size::AUTO),
            Value::Tuple(Some(name), items) if items.len() == 1 => {
                let n = items[0].as_f64()? as f32;
                match name.as_str() {
                    "Px" => Some(Size::px(n)),
                    "Percent" => Some(Size {
                        mode: SizeMode::Percent,
                        n,
                    }),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The `Val` as the file writes it.
    pub fn to_val(self) -> Value {
        match self.mode {
            SizeMode::Auto | SizeMode::Fr => Value::Ident("Auto".into()),
            SizeMode::Px => Value::Tuple(Some("Px".into()), vec![Value::Float(self.n as f64)]),
            SizeMode::Percent => {
                Value::Tuple(Some("Percent".into()), vec![Value::Float(self.n as f64)])
            }
        }
    }

    /// The value of a style prop (`12.0`, `"50%"`, `"auto"`).
    pub fn from_style(v: &Value) -> Option<Size> {
        match v {
            Value::Int(_) | Value::Float(_) => Some(Size::px(v.as_f64()? as f32)),
            Value::Str(s) => {
                let s = s.trim();
                if s == "auto" {
                    Some(Size::AUTO)
                } else if let Some(n) = s.strip_suffix('%') {
                    Some(Size {
                        mode: SizeMode::Percent,
                        n: n.trim().parse().ok()?,
                    })
                } else {
                    s.trim_end_matches("px").trim().parse().ok().map(Size::px)
                }
            }
            _ => None,
        }
    }

    /// The value of a style prop.
    pub fn to_style(self) -> Value {
        match self.mode {
            SizeMode::Auto | SizeMode::Fr => Value::str("auto"),
            SizeMode::Px => Value::Float(self.n as f64),
            SizeMode::Percent => Value::str(format!("{}%", self.n)),
        }
    }
}

/// A side of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Top.
    Top,
    /// Right.
    Right,
    /// Bottom.
    Bottom,
    /// Left.
    Left,
}

impl Side {
    /// Every side, in the order of a CSS shorthand.
    pub const ALL: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

    /// The field name of a `UiRect`.
    pub fn field(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Left => "left",
        }
    }
}

/// Four lengths (`padding`, `margin`, `border`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edges {
    /// Top.
    pub top: f32,
    /// Right.
    pub right: f32,
    /// Bottom.
    pub bottom: f32,
    /// Left.
    pub left: f32,
}

impl Edges {
    /// The same on every side.
    pub fn all(n: f32) -> Edges {
        Edges {
            top: n,
            right: n,
            bottom: n,
            left: n,
        }
    }

    /// Reads a `UiRect` (`(left: Px(8.0), ..)`; a side the file omits is 0). Other units read as 0:
    /// the handles are in pixels.
    pub fn from_val(v: &Value) -> Option<Edges> {
        let Value::Struct(_, fields) = v else {
            return None;
        };
        let side = |k: &str| {
            fields
                .iter()
                .find(|(f, _)| f == k)
                .and_then(|(_, v)| Size::from_val(v))
                .filter(|s| s.mode == SizeMode::Px)
                .map_or(0.0, |s| s.n)
        };
        Some(Edges {
            top: side("top"),
            right: side("right"),
            bottom: side("bottom"),
            left: side("left"),
        })
    }

    /// The `UiRect` as the file writes it.
    pub fn to_val(self) -> Value {
        let px = |n: f32| Size::px(n).to_val();
        Value::Struct(
            None,
            vec![
                ("left".into(), px(self.left)),
                ("right".into(), px(self.right)),
                ("top".into(), px(self.top)),
                ("bottom".into(), px(self.bottom)),
            ],
        )
    }

    /// The value of a style prop: a number when all four are equal, else `[t, r, b, l]`.
    pub fn to_style(self) -> Value {
        let f = |n: f32| Value::Float(n as f64);
        if self.top == self.right && self.right == self.bottom && self.bottom == self.left {
            f(self.top)
        } else {
            Value::List(vec![
                f(self.top),
                f(self.right),
                f(self.bottom),
                f(self.left),
            ])
        }
    }

    /// Reads the value of a style prop (a number, `[v, h]` or `[t, r, b, l]`).
    pub fn from_style(v: &Value) -> Option<Edges> {
        let n = |v: &Value| Size::from_style(v).map(|s| s.n);
        match v {
            Value::List(l) | Value::Tuple(None, l) => match l.as_slice() {
                [a] => Some(Edges::all(n(a)?)),
                [a, b] => Some(Edges {
                    top: n(a)?,
                    right: n(b)?,
                    bottom: n(a)?,
                    left: n(b)?,
                }),
                [a, b, c, d] => Some(Edges {
                    top: n(a)?,
                    right: n(b)?,
                    bottom: n(c)?,
                    left: n(d)?,
                }),
                _ => None,
            },
            one => n(one).map(Edges::all),
        }
    }

    /// The side by name.
    pub fn side(&self, s: Side) -> f32 {
        match s {
            Side::Top => self.top,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
            Side::Left => self.left,
        }
    }

    /// With one side changed.
    pub fn with(mut self, s: Side, n: f32) -> Edges {
        match s {
            Side::Top => self.top = n,
            Side::Right => self.right = n,
            Side::Bottom => self.bottom = n,
            Side::Left => self.left = n,
        }
        self
    }
}

/// `flex_direction`: `(label, the RON identifier)`.
pub const DIRECTIONS: [(&str, &str); 4] = [
    ("row", "Row"),
    ("column", "Column"),
    ("row_reverse", "RowReverse"),
    ("column_reverse", "ColumnReverse"),
];
/// `justify_content` (along the direction).
pub const JUSTIFY: [(&str, &str); 6] = [
    ("start", "FlexStart"),
    ("center", "Center"),
    ("end", "FlexEnd"),
    ("between", "SpaceBetween"),
    ("around", "SpaceAround"),
    ("evenly", "SpaceEvenly"),
];
/// `align_items` (across the direction).
pub const ALIGN: [(&str, &str); 4] = [
    ("start", "FlexStart"),
    ("center", "Center"),
    ("end", "FlexEnd"),
    ("stretch", "Stretch"),
];

// ---- style props as controls --------------------------------------------------------------------

/// How a prop is edited.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PropTy {
    /// A length: auto, px, %, fr.
    Size,
    /// Four lengths in pixels.
    Edges,
    /// A number.
    Number {
        /// Smallest.
        min: f32,
        /// Largest.
        max: f32,
        /// A step of the control.
        step: f32,
    },
    /// A colour.
    Color,
    /// One of a few words: `(label in the style sheet, RON identifier)`.
    Choice(&'static [(&'static str, &'static str)]),
    /// On or off.
    Bool,
    /// Text.
    Text,
    /// The tracks of a grid: a list of `200px`, `1fr`, `auto`, `minmax(100px, 1fr)`.
    Tracks,
}

/// The groups of the layout panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Display, direction, wrap, justify, align, gap, columns.
    Layout,
    /// Width, height and their limits.
    Size,
    /// Padding, margin, border.
    Spacing,
    /// Position, offsets, grow, shrink, z.
    Position,
    /// Colours, radius, text.
    Look,
}

impl Group {
    /// Every group in order.
    pub const ALL: [Group; 5] = [
        Group::Layout,
        Group::Size,
        Group::Spacing,
        Group::Position,
        Group::Look,
    ];

    /// The title of the section.
    pub fn title(self) -> &'static str {
        match self {
            Group::Layout => "Layout",
            Group::Size => "Size",
            Group::Spacing => "Spacing",
            Group::Position => "Position",
            Group::Look => "Look",
        }
    }
}

/// One prop of the layout panel and the style editor.
#[derive(Clone, Copy, Debug)]
pub struct PropSpec {
    /// The key in a style sheet (`padding`).
    pub key: &'static str,
    /// What the panel calls it.
    pub label: &'static str,
    /// Its section.
    pub group: Group,
    /// How it is edited.
    pub ty: PropTy,
}

const DISPLAY: &[(&str, &str)] = &[("flex", "Flex"), ("grid", "Grid"), ("none", "None")];
const POSITION: &[(&str, &str)] = &[("relative", "Relative"), ("absolute", "Absolute")];
const OVERFLOW: &[(&str, &str)] = &[
    ("visible", "(x: Visible, y: Visible)"),
    ("clip", "(x: Clip, y: Clip)"),
    ("scroll", "(x: Visible, y: Scroll)"),
    ("scroll_x", "(x: Scroll, y: Visible)"),
];
const TEXT_ALIGN: &[(&str, &str)] = &[("left", "Left"), ("center", "Center"), ("right", "Right")];
const DIRECTION: &[(&str, &str)] = &DIRECTIONS;
const JUSTIFY_T: &[(&str, &str)] = &JUSTIFY;
const ALIGN_T: &[(&str, &str)] = &ALIGN;
/// `align_self`: `auto` follows the parent's `align`.
const SELF_T: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("start", "FlexStart"),
    ("center", "Center"),
    ("end", "FlexEnd"),
    ("stretch", "Stretch"),
];
/// `justify_self` (Bevy's `JustifySelf` has `Start` and `End`).
const JSELF_T: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("start", "Start"),
    ("center", "Center"),
    ("end", "End"),
    ("stretch", "Stretch"),
];

/// The props the editor offers, in the order of the panel.
pub const PROPS: &[PropSpec] = &[
    PropSpec {
        key: "display",
        label: "Display",
        group: Group::Layout,
        ty: PropTy::Choice(DISPLAY),
    },
    PropSpec {
        key: "direction",
        label: "Direction",
        group: Group::Layout,
        ty: PropTy::Choice(DIRECTION),
    },
    PropSpec {
        key: "wrap",
        label: "Wrap",
        group: Group::Layout,
        ty: PropTy::Bool,
    },
    PropSpec {
        key: "justify",
        label: "Justify",
        group: Group::Layout,
        ty: PropTy::Choice(JUSTIFY_T),
    },
    PropSpec {
        key: "align",
        label: "Align",
        group: Group::Layout,
        ty: PropTy::Choice(ALIGN_T),
    },
    PropSpec {
        key: "gap",
        label: "Gap",
        group: Group::Layout,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "columns",
        label: "Columns",
        group: Group::Layout,
        ty: PropTy::Tracks,
    },
    PropSpec {
        key: "rows",
        label: "Rows",
        group: Group::Layout,
        ty: PropTy::Tracks,
    },
    PropSpec {
        key: "width",
        label: "Width",
        group: Group::Size,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "height",
        label: "Height",
        group: Group::Size,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "min_width",
        label: "Min width",
        group: Group::Size,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "max_width",
        label: "Max width",
        group: Group::Size,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "min_height",
        label: "Min height",
        group: Group::Size,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "max_height",
        label: "Max height",
        group: Group::Size,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "padding",
        label: "Padding",
        group: Group::Spacing,
        ty: PropTy::Edges,
    },
    PropSpec {
        key: "margin",
        label: "Margin",
        group: Group::Spacing,
        ty: PropTy::Edges,
    },
    PropSpec {
        key: "border",
        label: "Border",
        group: Group::Spacing,
        ty: PropTy::Edges,
    },
    PropSpec {
        key: "position",
        label: "Position",
        group: Group::Position,
        ty: PropTy::Choice(POSITION),
    },
    PropSpec {
        key: "left",
        label: "Left",
        group: Group::Position,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "right",
        label: "Right",
        group: Group::Position,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "top",
        label: "Top",
        group: Group::Position,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "bottom",
        label: "Bottom",
        group: Group::Position,
        ty: PropTy::Size,
    },
    PropSpec {
        key: "align_self",
        label: "Align self",
        group: Group::Position,
        ty: PropTy::Choice(SELF_T),
    },
    PropSpec {
        key: "justify_self",
        label: "Justify self",
        group: Group::Position,
        ty: PropTy::Choice(JSELF_T),
    },
    PropSpec {
        key: "grow",
        label: "Grow",
        group: Group::Position,
        ty: PropTy::Number {
            min: 0.0,
            max: 100.0,
            step: 0.5,
        },
    },
    PropSpec {
        key: "shrink",
        label: "Shrink",
        group: Group::Position,
        ty: PropTy::Number {
            min: 0.0,
            max: 100.0,
            step: 0.5,
        },
    },
    PropSpec {
        key: "z",
        label: "Z index",
        group: Group::Position,
        ty: PropTy::Number {
            min: -1000.0,
            max: 1000.0,
            step: 1.0,
        },
    },
    PropSpec {
        key: "background",
        label: "Background",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "color",
        label: "Text colour",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "border_color",
        label: "Border colour",
        group: Group::Look,
        ty: PropTy::Color,
    },
    PropSpec {
        key: "radius",
        label: "Radius",
        group: Group::Look,
        ty: PropTy::Number {
            min: 0.0,
            max: 512.0,
            step: 1.0,
        },
    },
    PropSpec {
        key: "font_size",
        label: "Font size",
        group: Group::Look,
        ty: PropTy::Number {
            min: 1.0,
            max: 512.0,
            step: 1.0,
        },
    },
    PropSpec {
        key: "text_align",
        label: "Text align",
        group: Group::Look,
        ty: PropTy::Choice(TEXT_ALIGN),
    },
    PropSpec {
        key: "overflow",
        label: "Overflow",
        group: Group::Look,
        ty: PropTy::Choice(OVERFLOW),
    },
];

/// The spec of a prop.
pub fn prop_spec(key: &str) -> Option<&'static PropSpec> {
    PROPS.iter().find(|p| p.key == key)
}

/// The component field that carries a prop (the first part it writes): `(component, field)`; an empty
/// field is the whole component.
pub fn primary(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "width" | "height" | "min_width" | "min_height" | "max_width" | "max_height" | "left"
        | "right" | "top" | "bottom" | "padding" | "margin" | "border" | "align_self"
        | "justify_self" | "display" | "overflow" => {
            ("Node", PROPS.iter().find(|p| p.key == key)?.key)
        }
        "gap" => ("Node", "row_gap"),
        "direction" => ("Node", "flex_direction"),
        "wrap" => ("Node", "flex_wrap"),
        "grow" => ("Node", "flex_grow"),
        "shrink" => ("Node", "flex_shrink"),
        "align" => ("Node", "align_items"),
        "justify" => ("Node", "justify_content"),
        "position" => ("Node", "position_type"),
        "columns" => ("Node", "grid_template_columns"),
        "rows" => ("Node", "grid_template_rows"),
        "radius" => ("Node", "border_radius"),
        "background" => ("BackgroundColor", ""),
        "color" => ("TextColor", ""),
        "border_color" => ("BorderColor", ""),
        "font_size" => ("TextFont", "font_size"),
        "text_align" => ("TextLayout", "justify"),
        "z" => ("GlobalZIndex", ""),
        _ => return None,
    })
}

/// A colour as `#rrggbb` (`#rrggbbaa` with transparency).
pub fn hex_of(c: [f32; 4]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    if (c[3] - 1.0).abs() < 1e-3 {
        format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
    } else {
        format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            b(c[0]),
            b(c[1]),
            b(c[2]),
            b(c[3])
        )
    }
}

/// A colour as a component stores it (`Srgba((red: 1.0, green: 0.5, blue: 0.0, alpha: 1.0))`), as
/// sRGB `[r, g, b, a]`.
pub fn color_of_component(v: &Value) -> Option<[f32; 4]> {
    match v {
        Value::Tuple(_, items) if items.len() == 1 => color_of_component(&items[0]),
        Value::Struct(_, fields) => {
            let f = |k: &str| {
                fields
                    .iter()
                    .find(|(n, _)| n == k)
                    .and_then(|(_, v)| v.as_f64())
                    .map(|x| x as f32)
            };
            Some([
                f("red")?,
                f("green")?,
                f("blue")?,
                f("alpha").unwrap_or(1.0),
            ])
        }
        other => ui::color_of(other),
    }
}

fn label_of(table: &[(&str, &str)], ron: &str) -> Option<String> {
    table
        .iter()
        .find(|(_, r)| *r == ron)
        .map(|(l, _)| (*l).to_string())
}

/// The value of a style prop as the entity's components say it (`None`: they do not set it, or it is
/// in a form the controls do not read).
pub fn read_prop(e: &SceneEntity, key: &str) -> Option<Value> {
    let spec = prop_spec(key)?;
    let (comp, field) = primary(key)?;
    let c = e.component(comp)?;
    let v = if field.is_empty() {
        // a newtype component: `(value)`
        match &c.value {
            Value::Tuple(_, items) if items.len() == 1 => &items[0],
            other => other,
        }
    } else {
        c.value.at(&[field])?
    };
    let ident = |v: &Value| -> Option<String> {
        match v {
            Value::Ident(i) => Some(i.clone()),
            _ => None,
        }
    };
    match (spec.ty, key) {
        (PropTy::Size, _) => Size::from_val(v).map(Size::to_style),
        (PropTy::Edges, _) => Edges::from_val(v).map(Edges::to_style),
        (PropTy::Color, "border_color") => {
            color_of_component(v.at(&["top"])?).map(|c| Value::str(hex_of(c)))
        }
        (PropTy::Color, _) => color_of_component(v).map(|c| Value::str(hex_of(c))),
        (PropTy::Bool, _) => Some(Value::Bool(ident(v)? == "Wrap")),
        (PropTy::Choice(t), "overflow") => {
            let x = v.at(&["x"]).and_then(ident)?;
            let y = v.at(&["y"]).and_then(ident)?;
            label_of(t, &format!("(x: {x}, y: {y})")).map(Value::str)
        }
        (PropTy::Choice(t), _) => label_of(t, &ident(v)?).map(Value::str),
        (PropTy::Number { .. }, "radius") => {
            let tl = v.at(&["top_left", "x"])?;
            Size::from_val(tl).map(|s| Value::Float(s.n as f64))
        }
        (PropTy::Number { .. }, "font_size") => Size::from_val(v).map(|s| Value::Float(s.n as f64)),
        (PropTy::Tracks, _) => {
            let Value::List(l) = v else { return None };
            let mut tracks = Vec::new();
            for t in l {
                tracks.extend(Track::from_value(t)?);
            }
            (!tracks.is_empty())
                .then(|| Value::List(tracks.iter().map(|t| Value::str(t.text())).collect()))
        }
        (PropTy::Number { .. }, _) => match v {
            Value::Tuple(_, items) if items.len() == 1 => items[0].as_f64().map(Value::Float),
            other => other.as_f64().map(Value::Float),
        },
        (PropTy::Text, _) => v.as_str().map(Value::str),
    }
}

/// The tracks a `columns` / `rows` prop value says, as the style form (`["200px", "1fr"]`).
pub fn tracks_of(v: &Value) -> Vec<Track> {
    ui::tracks_of_style(v).unwrap_or_default()
}

/// The style form of a list of tracks.
pub fn tracks_value(tracks: &[Track]) -> Value {
    Value::List(tracks.iter().map(|t| Value::str(t.text())).collect())
}

/// The component fields a style prop writes: `(component, field, value)`. An error says why the value
/// does not fit the prop.
pub fn prop_writes(
    key: &str,
    value: &Value,
) -> std::result::Result<Vec<(String, String, Value)>, String> {
    let parts = ui::prop_parts(key, value)?;
    parts
        .into_iter()
        .map(|(c, f, ron)| {
            Value::parse(&ron)
                .map(|v| (c, f, v))
                .map_err(|e| format!("`{key}`: {e}"))
        })
        .collect()
}

/// Sets a style prop of widget `id` as its own value (a local override), one undo step; with `gesture`
/// a drag is one step.
pub fn set_prop(
    doc: &mut Document,
    id: &str,
    key: &str,
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    let writes = prop_writes(key, value).map_err(SceneOpError::Refused)?;
    let name = scene::read(doc)?
        .get(id)
        .map(|e| e.name.clone())
        .unwrap_or_default();
    let label = format!("Set {key} of {name}");
    let run = |d: &mut Document| apply_writes(d, id, &writes, gesture);
    // A drag is one step: its edits share a gesture key (a group would make each one a step).
    if gesture.is_some() {
        doc.gesture_scope(&format!("ui:{id}"), &label, run)
    } else {
        doc.group(&label, run)
    }
}

/// The writes of one prop on one widget. The gesture ends with its last write, not with the first.
fn apply_writes(
    d: &mut Document,
    id: &str,
    writes: &[(String, String, Value)],
    gesture: Option<bool>,
) -> Result<()> {
    let last = writes.len().saturating_sub(1);
    for (n, (comp, field, v)) in writes.iter().enumerate() {
        let path: Vec<&str> = if field.is_empty() {
            vec![]
        } else {
            vec![field.as_str()]
        };
        let g = gesture.map(|fin| fin && n == last);
        set_local(d, id, comp, &path, v, g)?;
    }
    Ok(())
}

/// Takes the widget's own value of a style prop away (the class's value shows again). `Ok(false)`: it
/// had none.
pub fn reset_prop(doc: &mut Document, id: &str, key: &str) -> Result<bool> {
    let writes = prop_writes(key, &Value::Unit).unwrap_or_else(|_| Vec::new());
    let mut fields: Vec<(String, String)> = writes.into_iter().map(|(c, f, _)| (c, f)).collect();
    if fields.is_empty() {
        let (c, f) =
            primary(key).ok_or_else(|| SceneOpError::Refused(format!("`{key}` is not a prop")))?;
        fields.push((c.to_string(), f.to_string()));
    }
    let mut any = false;
    doc.group(&format!("Reset {key}"), |d| {
        for (c, f) in &fields {
            let path: Vec<&str> = if f.is_empty() {
                vec![]
            } else {
                vec![f.as_str()]
            };
            any |= reset_local(d, id, c, &path)?;
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(any)
}

/// Sets a style prop of every widget in `ids` (the multi-selection's shared properties), **one**
/// undo step. With `gesture` a drag is one step.
pub fn set_prop_many(
    doc: &mut Document,
    ids: &[String],
    key: &str,
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    if ids.len() == 1 {
        return set_prop(doc, &ids[0], key, value, gesture);
    }
    let writes = prop_writes(key, value).map_err(SceneOpError::Refused)?;
    let label = format!("Set {key} of {} widgets", ids.len());
    let run = |d: &mut Document| {
        let last = ids.len().saturating_sub(1);
        for (n, id) in ids.iter().enumerate() {
            apply_writes(d, id, &writes, gesture.map(|fin| fin && n == last))?;
        }
        Ok::<(), SceneOpError>(())
    };
    if gesture.is_some() {
        doc.gesture_scope("ui:multi", &label, run)
    } else {
        doc.group(&label, run)
    }
}

/// Takes the widgets' own value of a prop away, one undo step. How many had one.
pub fn reset_prop_many(doc: &mut Document, ids: &[String], key: &str) -> Result<usize> {
    let mut n = 0;
    doc.group(&format!("Reset {key}"), |d| {
        for id in ids {
            n += usize::from(reset_prop(d, id, key)?);
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(n)
}

// ---- anchors ---------------------------------------------------------------------------------------

/// Where an absolutely positioned widget sits in its parent: the nine places of a 3x3 grid, or
/// stretched to all four sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Top left corner.
    TopLeft,
    /// Top edge, centred.
    TopCenter,
    /// Top right corner.
    TopRight,
    /// Left edge, centred.
    MiddleLeft,
    /// The middle.
    Center,
    /// Right edge, centred.
    MiddleRight,
    /// Bottom left corner.
    BottomLeft,
    /// Bottom edge, centred.
    BottomCenter,
    /// Bottom right corner.
    BottomRight,
    /// All four sides at the margin.
    Stretch,
}

impl Anchor {
    /// The nine places in reading order, then stretch.
    pub const ALL: [Anchor; 10] = [
        Anchor::TopLeft,
        Anchor::TopCenter,
        Anchor::TopRight,
        Anchor::MiddleLeft,
        Anchor::Center,
        Anchor::MiddleRight,
        Anchor::BottomLeft,
        Anchor::BottomCenter,
        Anchor::BottomRight,
        Anchor::Stretch,
    ];

    /// What the button says.
    pub fn label(self) -> &'static str {
        match self {
            Anchor::TopLeft => "top left",
            Anchor::TopCenter => "top",
            Anchor::TopRight => "top right",
            Anchor::MiddleLeft => "left",
            Anchor::Center => "center",
            Anchor::MiddleRight => "right",
            Anchor::BottomLeft => "bottom left",
            Anchor::BottomCenter => "bottom",
            Anchor::BottomRight => "bottom right",
            Anchor::Stretch => "stretch",
        }
    }

    /// A stable word for ids.
    pub fn id(self) -> &'static str {
        match self {
            Anchor::TopLeft => "top_left",
            Anchor::TopCenter => "top_center",
            Anchor::TopRight => "top_right",
            Anchor::MiddleLeft => "middle_left",
            Anchor::Center => "center",
            Anchor::MiddleRight => "middle_right",
            Anchor::BottomLeft => "bottom_left",
            Anchor::BottomCenter => "bottom_center",
            Anchor::BottomRight => "bottom_right",
            Anchor::Stretch => "stretch",
        }
    }

    /// Column and row of the 3x3 grid (0 left/top .. 2 right/bottom); stretch has none.
    pub fn cell(self) -> Option<(u8, u8)> {
        Some(match self {
            Anchor::TopLeft => (0, 0),
            Anchor::TopCenter => (1, 0),
            Anchor::TopRight => (2, 0),
            Anchor::MiddleLeft => (0, 1),
            Anchor::Center => (1, 1),
            Anchor::MiddleRight => (2, 1),
            Anchor::BottomLeft => (0, 2),
            Anchor::BottomCenter => (1, 2),
            Anchor::BottomRight => (2, 2),
            Anchor::Stretch => return None,
        })
    }
}

/// The props an anchor sets, in the order they are written (`position` first). `margin` is the
/// distance from the sides the widget touches. A centred axis leaves both insets `auto` and centres
/// with `justify_self` / `align_self`, so it needs no size.
pub fn anchor_props(a: Anchor, margin: f32) -> Vec<(&'static str, Value)> {
    let auto = || Value::str("auto");
    let m = || Value::Float(margin as f64);
    let (col, row) = a.cell().unwrap_or((1, 1));
    let stretch = a == Anchor::Stretch;
    let mut v = vec![("position", Value::str("absolute"))];
    // horizontal: 0 left, 1 centre, 2 right
    let (left, right, js) = if stretch {
        (m(), m(), "auto")
    } else {
        match col {
            0 => (m(), auto(), "auto"),
            1 => (auto(), auto(), "center"),
            _ => (auto(), m(), "auto"),
        }
    };
    let (top, bottom, als) = if stretch {
        (m(), m(), "auto")
    } else {
        match row {
            0 => (m(), auto(), "auto"),
            1 => (auto(), auto(), "center"),
            _ => (auto(), m(), "auto"),
        }
    };
    v.push(("left", left));
    v.push(("right", right));
    v.push(("top", top));
    v.push(("bottom", bottom));
    v.push(("justify_self", Value::str(js)));
    v.push(("align_self", Value::str(als)));
    if stretch {
        // a size would stop the insets from stretching
        v.push(("width", auto()));
        v.push(("height", auto()));
    }
    v
}

/// Anchors every widget in `ids`, one undo step.
///
/// A flex parent centres an absolute child along its cross axis only (`align_self`); along its main
/// axis the Studio gives the centre as pixels, `main` holding `(id, left, top)` for each widget that
/// needs it (computed from the laid-out boxes by the caller).
pub fn set_anchor(
    doc: &mut Document,
    ids: &[String],
    a: Anchor,
    margin: f32,
    main: &[(String, Option<f32>, Option<f32>)],
) -> Result<()> {
    let props = anchor_props(a, margin);
    doc.group(&format!("Anchor {}", a.label()), |d| {
        for id in ids {
            for (k, v) in &props {
                set_prop(d, id, k, v, None)?;
            }
            if let Some((_, l, t)) = main.iter().find(|m| &m.0 == id) {
                if let Some(l) = l {
                    set_prop(d, id, "left", &Size::px(round(*l)).to_style(), None)?;
                }
                if let Some(t) = t {
                    set_prop(d, id, "top", &Size::px(round(*t)).to_style(), None)?;
                }
            }
        }
        Ok::<(), SceneOpError>(())
    })
}

/// The anchor a widget has (its own and its class's props, so pass a styled scene's entity), if it
/// is one of the presets with any margin.
pub fn anchor_of(e: &SceneEntity) -> Option<Anchor> {
    let word = |k: &str| match read_prop(e, k) {
        Some(Value::Str(s)) => Some(s),
        _ => None,
    };
    if word("position").as_deref() != Some("absolute") {
        return None;
    }
    let set = |k: &str| {
        read_prop(e, k)
            .and_then(|v| Size::from_style(&v))
            .is_some_and(|s| s.mode != SizeMode::Auto)
    };
    let (l, r, t, b) = (set("left"), set("right"), set("top"), set("bottom"));
    let js = word("justify_self").unwrap_or_else(|| "auto".into());
    let als = word("align_self").unwrap_or_else(|| "auto".into());
    let col = match (l, r, js.as_str()) {
        (true, true, _) => 3,
        (true, false, _) => 0,
        (false, true, _) => 2,
        (false, false, "center") => 1,
        _ => return None,
    };
    let row = match (t, b, als.as_str()) {
        (true, true, _) => 3,
        (true, false, _) => 0,
        (false, true, _) => 2,
        (false, false, "center") => 1,
        _ => return None,
    };
    Some(match (col, row) {
        (3, 3) => Anchor::Stretch,
        (0, 0) => Anchor::TopLeft,
        (1, 0) => Anchor::TopCenter,
        (2, 0) => Anchor::TopRight,
        (0, 1) => Anchor::MiddleLeft,
        (1, 1) => Anchor::Center,
        (2, 1) => Anchor::MiddleRight,
        (0, 2) => Anchor::BottomLeft,
        (1, 2) => Anchor::BottomCenter,
        (2, 2) => Anchor::BottomRight,
        _ => return None,
    })
}

// ---- align and distribute ----------------------------------------------------------------------------

/// What an alignment lines up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignTo {
    /// Left edges.
    Left,
    /// Horizontal centres.
    HCenter,
    /// Right edges.
    Right,
    /// Top edges.
    Top,
    /// Vertical centres.
    VCenter,
    /// Bottom edges.
    Bottom,
}

impl AlignTo {
    /// Every alignment in order.
    pub const ALL: [AlignTo; 6] = [
        AlignTo::Left,
        AlignTo::HCenter,
        AlignTo::Right,
        AlignTo::Top,
        AlignTo::VCenter,
        AlignTo::Bottom,
    ];

    /// What the button says.
    pub fn label(self) -> &'static str {
        match self {
            AlignTo::Left => "align left",
            AlignTo::HCenter => "align centres horizontally",
            AlignTo::Right => "align right",
            AlignTo::Top => "align top",
            AlignTo::VCenter => "align centres vertically",
            AlignTo::Bottom => "align bottom",
        }
    }

    /// A stable word for ids.
    pub fn id(self) -> &'static str {
        match self {
            AlignTo::Left => "left",
            AlignTo::HCenter => "hcenter",
            AlignTo::Right => "right",
            AlignTo::Top => "top",
            AlignTo::VCenter => "vcenter",
            AlignTo::Bottom => "bottom",
        }
    }
}

/// A widget the align and distribute tools move: its box on the canvas (document pixels), where its
/// parent's box starts (an absolute widget's `left` and `top` count from there), and whether it is
/// positioned absolutely at all.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The widget.
    pub id: String,
    /// Its box.
    pub rect: Rect,
    /// The point its `left` and `top` count from: the top left of its parent's box plus its own margin.
    pub origin: [f32; 2],
    /// `position: absolute`.
    pub absolute: bool,
    /// Pinned to both sides on an axis (`left` and `right`, or `top` and `bottom`) with no size of
    /// its own: moving it must give it the size it has, or it would shrink to its content.
    pub stretch: (bool, bool),
}

/// A move of a widget: the new `left` and `top` (px), each only when it changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    /// The widget.
    pub id: String,
    /// New `left` (`right` goes `auto`: the widget is pinned to its top left from here on).
    pub left: Option<f32>,
    /// New `top` (`bottom` goes `auto`).
    pub top: Option<f32>,
    /// The width to keep, for a widget that was stretched between both sides.
    pub width: Option<f32>,
    /// The height to keep, for a widget that was stretched between top and bottom.
    pub height: Option<f32>,
}

fn need_absolute(items: &[Placed]) -> std::result::Result<(), String> {
    match items.iter().find(|i| !i.absolute) {
        Some(i) => Err(format!(
            "`{}` is laid out by its parent: align and distribute move absolutely positioned widgets (give it an anchor first)",
            i.id
        )),
        None => Ok(()),
    }
}

/// Where each widget goes to line up on the box all of them cover. Two or more widgets.
pub fn align_moves(items: &[Placed], to: AlignTo) -> std::result::Result<Vec<Move>, String> {
    if items.len() < 2 {
        return Err("Align needs two or more widgets selected".into());
    }
    need_absolute(items)?;
    let x0 = items.iter().map(|i| i.rect.x).fold(f32::MAX, f32::min);
    let y0 = items.iter().map(|i| i.rect.y).fold(f32::MAX, f32::min);
    let x1 = items
        .iter()
        .map(|i| i.rect.x + i.rect.w)
        .fold(f32::MIN, f32::max);
    let y1 = items
        .iter()
        .map(|i| i.rect.y + i.rect.h)
        .fold(f32::MIN, f32::max);
    let mut out = Vec::new();
    for i in items {
        let (mut left, mut top) = (None, None);
        match to {
            AlignTo::Left => left = Some(x0 - i.origin[0]),
            AlignTo::HCenter => left = Some((x0 + x1) / 2.0 - i.rect.w / 2.0 - i.origin[0]),
            AlignTo::Right => left = Some(x1 - i.rect.w - i.origin[0]),
            AlignTo::Top => top = Some(y0 - i.origin[1]),
            AlignTo::VCenter => top = Some((y0 + y1) / 2.0 - i.rect.h / 2.0 - i.origin[1]),
            AlignTo::Bottom => top = Some(y1 - i.rect.h - i.origin[1]),
        }
        out.push(Move {
            id: i.id.clone(),
            left,
            top,
            width: (left.is_some() && i.stretch.0).then_some(i.rect.w),
            height: (top.is_some() && i.stretch.1).then_some(i.rect.h),
        });
    }
    Ok(out)
}

/// Where each widget goes to leave equal gaps between neighbours along an axis, the first and the
/// last staying. Three or more widgets.
pub fn distribute_moves(
    items: &[Placed],
    horizontal: bool,
) -> std::result::Result<Vec<Move>, String> {
    if items.len() < 3 {
        return Err("Distribute needs three or more widgets selected".into());
    }
    need_absolute(items)?;
    type Axis = fn(&Rect) -> f32;
    let (pos, len): (Axis, Axis) = if horizontal {
        (|r| r.x, |r| r.w)
    } else {
        (|r| r.y, |r| r.h)
    };
    let mut order: Vec<&Placed> = items.iter().collect();
    order.sort_by(|a, b| pos(&a.rect).total_cmp(&pos(&b.rect)));
    let first = pos(&order[0].rect);
    let last = order.last().map_or(first, |l| pos(&l.rect) + len(&l.rect));
    let total: f32 = order.iter().map(|i| len(&i.rect)).sum();
    let gap = (last - first - total) / (order.len() - 1) as f32;
    let mut at = first;
    let mut out = Vec::new();
    for i in order {
        let o = if horizontal { i.origin[0] } else { i.origin[1] };
        let v = Some(at - o);
        out.push(if horizontal {
            Move {
                id: i.id.clone(),
                left: v,
                top: None,
                width: i.stretch.0.then_some(i.rect.w),
                height: None,
            }
        } else {
            Move {
                id: i.id.clone(),
                left: None,
                top: v,
                width: None,
                height: i.stretch.1.then_some(i.rect.h),
            }
        });
        at += len(&i.rect) + gap;
    }
    Ok(out)
}

/// Writes the moves (`left` and `top` in pixels), one undo step.
pub fn apply_moves(doc: &mut Document, moves: &[Move], label: &str) -> Result<()> {
    doc.group(label, |d| {
        for m in moves {
            if let Some(w) = m.width {
                set_prop(d, &m.id, "width", &Size::px(round(w)).to_style(), None)?;
            }
            if let Some(h) = m.height {
                set_prop(d, &m.id, "height", &Size::px(round(h)).to_style(), None)?;
            }
            if let Some(l) = m.left {
                set_prop(d, &m.id, "left", &Size::px(round(l)).to_style(), None)?;
                set_prop(d, &m.id, "right", &Size::AUTO.to_style(), None)?;
                set_prop(d, &m.id, "justify_self", &Value::str("auto"), None)?;
            }
            if let Some(t) = m.top {
                set_prop(d, &m.id, "top", &Size::px(round(t)).to_style(), None)?;
                set_prop(d, &m.id, "bottom", &Size::AUTO.to_style(), None)?;
                set_prop(d, &m.id, "align_self", &Value::str("auto"), None)?;
            }
        }
        Ok::<(), SceneOpError>(())
    })
}

/// Whole hundredths: positions that read well in the file.
fn round(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// Where a style prop of a widget comes from.
pub fn prop_origin(resolved: &Scene, sheets: &[&StyleSheet], id: &str, key: &str) -> Origin {
    match primary(key) {
        Some((c, f)) if !f.is_empty() => origin(resolved, sheets, id, c, f),
        Some((c, _)) => {
            let Some(e) = resolved.get(id) else {
                return Origin::Default;
            };
            if e.component(c).is_some() {
                return Origin::Local;
            }
            match ui::class_origin(sheets, &ui::class_names_of(e), c, "") {
                Some(n) => Origin::Class(n),
                None => Origin::Default,
            }
        }
        None => Origin::Default,
    }
}

// ---- the controller ----------------------------------------------------------------------------

/// A method of the controller an `on_click`/`on_change` can name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    /// Its name.
    pub name: String,
    /// 1-based line of its declaration.
    pub line: usize,
}

/// What the Studio knows of the document's controller.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controller {
    /// The stable name on the root (`hud::Hud`); `None`: the root carries no behaviour.
    pub behaviour: Option<String>,
    /// The file that declares it, absolute.
    pub file: Option<PathBuf>,
    /// The methods an event can call (`fn name(var self)`: only `self`, and no `@on` hook).
    pub methods: Vec<Method>,
    /// The fields a `{binding}` can read, with their type as written.
    pub fields: Vec<(String, String)>,
    /// The behaviour is not in the project's scripts (a typo, or the script does not compile yet).
    pub missing: bool,
}

/// The stable name of the behaviour on the document's root.
pub fn controller_name(scene: &Scene) -> Option<String> {
    ui::controller(scene).map(|(t, _)| t.to_string())
}

/// Reads the controller's methods and fields from its script's `text`. `short` is the type's name
/// (`Hud`).
pub fn read_controller(text: &str, short: &str) -> (Vec<Method>, Vec<(String, String)>) {
    use gobo_syntax::ast::{Item, TypeKind};
    let parsed = gobo_syntax::parse_module(text);
    let line_of = |off: u32| text[..(off as usize).min(text.len())].matches('\n').count() + 1;
    let ty_text = |t: &gobo_syntax::ast::TypeExpr| {
        let (a, b) = (t.span.start as usize, t.span.end as usize);
        text.get(a..b).unwrap_or("?").to_string()
    };
    let mut methods = Vec::new();
    let mut fields = Vec::new();
    for item in &parsed.module.items {
        match item {
            Item::Struct(s) if s.name.name == short => {
                for f in &s.fields {
                    fields.push((f.name.name.clone(), ty_text(&f.ty)));
                }
            }
            // `@behaviour struct` and its `impl` are one declaration once lowered
            Item::Behaviour(b) if b.name.name == short => {
                for f in &b.fields {
                    fields.push((f.name.name.clone(), ty_text(&f.ty)));
                }
                for m in &b.fns {
                    if m.params.len() == 1 && m.params[0].name.name == "self" && m.has_body {
                        methods.push(Method {
                            name: m.name.name.clone(),
                            line: line_of(m.span.start),
                        });
                    }
                }
            }
            Item::Impl(i) => {
                let named = matches!(&i.ty.kind, TypeKind::Named(n) if n == short)
                    || matches!(&i.ty.kind, TypeKind::Generic(n, _) if n == short);
                if !named || i.trait_name.is_some() {
                    continue;
                }
                for m in &i.methods {
                    let only_self = m.params.len() == 1 && m.params[0].name.name == "self";
                    let hook = m.attrs.iter().any(|a| a.name.name == "on");
                    if only_self && !hook && m.has_body {
                        methods.push(Method {
                            name: m.name.name.clone(),
                            line: line_of(m.span.start),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    (methods, fields)
}

/// Whether `name` can be an event's method: `Ok` when it is empty (no handler) or the controller has
/// it; the message of the error otherwise.
pub fn check_method(c: &Controller, name: &str) -> std::result::Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(());
    }
    let Some(b) = &c.behaviour else {
        return Err(format!(
            "the root has no controller, so `{name}` has nothing to call"
        ));
    };
    if c.missing {
        return Err(format!("the controller `{b}` is not in the scripts"));
    }
    if c.methods.iter().any(|m| m.name == name) {
        Ok(())
    } else {
        Err(format!(
            "`{b}` has no method `{name}` (fn {name}(var self))"
        ))
    }
}

/// The stub a missing method gets.
pub fn method_stub(name: &str) -> String {
    format!("    fn {name}(var self) {{\n    }}\n")
}

/// The text of the script with a stub of `name` added to the `impl short { .. }` block (a new block at
/// the end when there is none). Returns the new text and the 1-based line of the stub.
pub fn add_method_stub(text: &str, short: &str, name: &str) -> (String, usize) {
    if let Some(close) = impl_close(text, short) {
        let line_start = text[..close].rfind('\n').map_or(0, |n| n + 1);
        let own_line = text[line_start..close].trim().is_empty();
        let at = if own_line { line_start } else { close };
        let before = &text[..at];
        // a blank line between the last method and the stub, none right after `{`
        let sep = if before.trim_end().ends_with('{') {
            ""
        } else {
            "\n"
        };
        let stub = method_stub(name);
        let new = format!("{before}{sep}{stub}{}", &text[at..]);
        let line = new[..before.len() + sep.len()].matches('\n').count() + 1;
        return (new, line);
    }
    let mut new = text.trim_end().to_string();
    new.push_str(&format!("\n\nimpl {short} {{\n{}}}\n", method_stub(name)));
    let line = new.matches('\n').count() - 2;
    (new, line)
}

/// The offset of the `}` that closes `impl short { .. }` (comments and strings are skipped).
fn impl_close(text: &str, short: &str) -> Option<usize> {
    let head = format!("impl {short}");
    let mut from = 0;
    while let Some(i) = text[from..].find(&head) {
        let at = from + i;
        from = at + head.len();
        let rest = &text[from..];
        if !rest.trim_start().starts_with('{') {
            continue;
        }
        let open = from + rest.find('{')?;
        let (mut depth, mut in_str, mut line_comment) = (0usize, false, false);
        let bytes = text.as_bytes();
        let mut k = open;
        while k < bytes.len() {
            let c = bytes[k];
            if line_comment {
                line_comment = c != b'\n';
            } else if in_str {
                if c == b'\\' {
                    k += 1;
                } else if c == b'"' {
                    in_str = false;
                }
            } else {
                match c {
                    b'"' => in_str = true,
                    b'/' if bytes.get(k + 1) == Some(&b'/') => line_comment = true,
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(k);
                        }
                    }
                    _ => {}
                }
            }
            k += 1;
        }
        return None;
    }
    None
}

// ---- sample data -------------------------------------------------------------------------------

/// Values a designer types to see what a `{score}` binding will say: `score=1200`, `name=Ana`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SampleData {
    /// `(name, value)` in the order they were set.
    pub values: Vec<(String, String)>,
}

impl SampleData {
    /// Sets a value (adds the name when it is new).
    pub fn set(&mut self, name: &str, value: &str) {
        match self.values.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value.to_string(),
            None => self.values.push((name.to_string(), value.to_string())),
        }
    }

    /// Parses `a=1, b=two` (commas or newlines).
    pub fn parse(text: &str) -> SampleData {
        let mut s = SampleData::default();
        for part in text.split([',', '\n']) {
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim();
                if !k.is_empty() {
                    s.set(k, v.trim());
                }
            }
        }
        s
    }

    /// What a binding variable shows (`None`: no value set).
    pub fn get(&self, name: &str) -> Option<Shown> {
        let v = &self.values.iter().find(|(n, _)| n == name)?.1;
        Some(if let Ok(i) = v.parse::<i64>() {
            Shown::Int(i)
        } else if let Ok(f) = v.parse::<f64>() {
            Shown::Float(f)
        } else if v == "true" || v == "false" {
            Shown::Bool(v == "true")
        } else {
            Shown::Str(v.clone())
        })
    }

    /// `text` with its `{vars}` replaced (a variable with no value stays `?name`). Text with no binding
    /// is returned as it is.
    pub fn render(&self, text: &str) -> String {
        match Template::parse(text) {
            Some(t) => t.render(|v| self.get(v)),
            None => text.to_string(),
        }
    }
}

/// The text a `Text` component holds (a newtype `("..")`).
pub fn text_of(e: &SceneEntity) -> Option<&str> {
    let c = e.component("Text")?;
    c.value
        .items()
        .and_then(|i| i.first())
        .and_then(Value::as_str)
        .or_else(|| c.value.as_str())
}

/// The variables the texts of the document bind: `(name, first widget that uses it)`.
pub fn binding_vars(scene: &Scene) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for e in &scene.entities {
        let Some(t) = text_of(e).and_then(Template::parse) else {
            continue;
        };
        for v in t.vars() {
            let root = v.split('.').next().unwrap_or(v).to_string();
            if !out.iter().any(|(n, _)| *n == root) {
                out.push((root, e.id.clone()));
            }
        }
    }
    out
}

// ---- the canvas --------------------------------------------------------------------------------

/// A resolution the canvas can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    /// The name on the button.
    pub name: &'static str,
    /// Width in pixels.
    pub w: u32,
    /// Height in pixels.
    pub h: u32,
}

/// The presets: the common resolutions and aspect ratios.
pub const PRESETS: [Preset; 6] = [
    Preset {
        name: "1920×1080",
        w: 1920,
        h: 1080,
    },
    Preset {
        name: "1280×720",
        w: 1280,
        h: 720,
    },
    Preset {
        name: "800×600 (4:3)",
        w: 800,
        h: 600,
    },
    Preset {
        name: "1024×768 (4:3)",
        w: 1024,
        h: 768,
    },
    Preset {
        name: "Mobile portrait",
        w: 390,
        h: 844,
    },
    Preset {
        name: "Mobile landscape",
        w: 844,
        h: 390,
    },
];

/// The largest side the canvas renders (a bigger custom size is clamped).
pub const MAX_SIDE: u32 = 4096;

/// What the canvas shows behind the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Backdrop {
    /// A neutral dark game background.
    #[default]
    Game,
    /// A chequerboard (to see transparency).
    Checker,
    /// Plain light.
    Light,
}

/// The canvas: a resolution (the document's pixels), a zoom and a pan. Screen positions are in the
/// canvas surface's own pixels (its top left is `(0, 0)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    /// The resolution width.
    pub w: u32,
    /// The resolution height.
    pub h: u32,
    /// Screen pixels per document pixel.
    pub zoom: f32,
    /// Where the document's `(0, 0)` is on the surface.
    pub pan: [f32; 2],
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            w: 1280,
            h: 720,
            zoom: 1.0,
            pan: [0.0, 0.0],
        }
    }
}

impl Canvas {
    /// The smallest and largest zoom.
    pub const ZOOM: (f32, f32) = (0.1, 8.0);

    /// A canvas of `w`×`h` (clamped to `1..=MAX_SIDE`).
    pub fn sized(w: u32, h: u32) -> Canvas {
        Canvas {
            w: w.clamp(1, MAX_SIDE),
            h: h.clamp(1, MAX_SIDE),
            ..Canvas::default()
        }
    }

    /// Document pixels to the surface.
    pub fn to_screen(&self, p: [f32; 2]) -> [f32; 2] {
        [
            p[0] * self.zoom + self.pan[0],
            p[1] * self.zoom + self.pan[1],
        ]
    }

    /// A surface position to document pixels.
    pub fn to_doc(&self, p: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - self.pan[0]) / self.zoom,
            (p[1] - self.pan[1]) / self.zoom,
        ]
    }

    /// Zooms by `factor` keeping the surface position `at` over the same document point.
    pub fn zoom_at(&mut self, at: [f32; 2], factor: f32) {
        let doc = self.to_doc(at);
        self.zoom = (self.zoom * factor).clamp(Self::ZOOM.0, Self::ZOOM.1);
        self.pan = [at[0] - doc[0] * self.zoom, at[1] - doc[1] * self.zoom];
    }

    /// Moves the view by `d` surface pixels.
    pub fn pan_by(&mut self, d: [f32; 2]) {
        self.pan = [self.pan[0] + d[0], self.pan[1] + d[1]];
    }

    /// Zoom and pan so the whole resolution fits a surface of `size` with a margin, centred.
    pub fn fit(&mut self, size: [f32; 2]) {
        let m = 24.0;
        let z = ((size[0] - 2.0 * m) / self.w as f32).min((size[1] - 2.0 * m) / self.h as f32);
        self.zoom = z.clamp(Self::ZOOM.0, Self::ZOOM.1);
        self.pan = [
            (size[0] - self.w as f32 * self.zoom) / 2.0,
            (size[1] - self.h as f32 * self.zoom) / 2.0,
        ];
    }

    /// The safe area (title safe: 5 % inside every edge), `[x, y, w, h]` in document pixels.
    pub fn safe_area(&self) -> [f32; 4] {
        let (w, h) = (self.w as f32, self.h as f32);
        [w * 0.05, h * 0.05, w * 0.9, h * 0.9]
    }
}

/// A rectangle in document pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    /// Left.
    pub x: f32,
    /// Top.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// Whether the point is inside.
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] < self.x + self.w && p[1] >= self.y && p[1] < self.y + self.h
    }

    /// Grown by `e` on each side (the margin box of a border box).
    pub fn grown(&self, e: Edges) -> Rect {
        Rect {
            x: self.x - e.left,
            y: self.y - e.top,
            w: self.w + e.left + e.right,
            h: self.h + e.top + e.bottom,
        }
    }

    /// Shrunk by `e` on each side (the content box inside a padding).
    pub fn shrunk(&self, e: Edges) -> Rect {
        Rect {
            x: self.x + e.left,
            y: self.y + e.top,
            w: (self.w - e.left - e.right).max(0.0),
            h: (self.h - e.top - e.bottom).max(0.0),
        }
    }
}

/// A node as the canvas laid it out: its id, its box and how deep it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    /// The widget's id.
    pub id: String,
    /// Its border box in document pixels.
    pub rect: Rect,
    /// 0 for the root's children.
    pub depth: usize,
}

/// The widget under `p`: the deepest one that contains it (the last one among equals: it is drawn
/// over the others).
pub fn hit_test(laid: &[Laid], p: [f32; 2]) -> Option<&str> {
    let mut best: Option<&Laid> = None;
    for l in laid {
        if l.rect.contains(p) && best.is_none_or(|b| l.depth >= b.depth) {
            best = Some(l);
        }
    }
    best.map(|l| l.id.as_str())
}

/// A handle of the selection box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// North.
    N,
    /// North east.
    NE,
    /// East.
    E,
    /// South east.
    SE,
    /// South.
    S,
    /// South west.
    SW,
    /// West.
    W,
    /// North west.
    NW,
}

impl Handle {
    /// Every handle.
    pub const ALL: [Handle; 8] = [
        Handle::NW,
        Handle::N,
        Handle::NE,
        Handle::E,
        Handle::SE,
        Handle::S,
        Handle::SW,
        Handle::W,
    ];

    /// Where the handle is on `r` (document pixels).
    pub fn at(self, r: Rect) -> [f32; 2] {
        let (l, c, rt) = (r.x, r.x + r.w / 2.0, r.x + r.w);
        let (t, m, b) = (r.y, r.y + r.h / 2.0, r.y + r.h);
        match self {
            Handle::NW => [l, t],
            Handle::N => [c, t],
            Handle::NE => [rt, t],
            Handle::E => [rt, m],
            Handle::SE => [rt, b],
            Handle::S => [c, b],
            Handle::SW => [l, b],
            Handle::W => [l, m],
        }
    }

    /// Whether the handle moves the left, right, top or bottom edge.
    fn edges(self) -> (bool, bool, bool, bool) {
        match self {
            Handle::NW => (true, false, true, false),
            Handle::N => (false, false, true, false),
            Handle::NE => (false, true, true, false),
            Handle::E => (false, true, false, false),
            Handle::SE => (false, true, false, true),
            Handle::S => (false, false, false, true),
            Handle::SW => (true, false, false, true),
            Handle::W => (true, false, false, false),
        }
    }
}

/// The new `(width, height)` in pixels when `handle` is dragged by `d` document pixels from `start`
/// (never below 1; `snap` rounds to whole pixels).
pub fn resize(start: Rect, handle: Handle, d: [f32; 2], snap: bool) -> (f32, f32) {
    let (l, r, t, b) = handle.edges();
    let mut w = start.w
        + if r {
            d[0]
        } else if l {
            -d[0]
        } else {
            0.0
        };
    let mut h = start.h
        + if b {
            d[1]
        } else if t {
            -d[1]
        } else {
            0.0
        };
    if snap {
        w = w.round();
        h = h.round();
    }
    (w.max(1.0), h.max(1.0))
}

/// Whether a handle changes the width, the height.
pub fn handle_axes(handle: Handle) -> (bool, bool) {
    let (l, r, t, b) = handle.edges();
    (l || r, t || b)
}

/// The padding or margin a drag of one side's handle gives: `start` with `side` changed by `delta`
/// document pixels (the caller signs it for the handle's direction). Never negative.
pub fn drag_edge(start: Edges, side: Side, delta: f32, snap: bool) -> Edges {
    let mut n = start.side(side) + delta;
    if snap {
        n = n.round();
    }
    start.with(side, n.max(0.0))
}

/// A drop position among the children of a container: the sibling to go before, from where the
/// pointer is along the main axis (`row`: x, else y); `None` is after the last one.
pub fn drop_before(children: &[(String, Rect)], row: bool, p: [f32; 2]) -> Option<&str> {
    for (id, r) in children {
        let mid = if row {
            r.x + r.w / 2.0
        } else {
            r.y + r.h / 2.0
        };
        let at = if row { p[0] } else { p[1] };
        if at < mid {
            return Some(id.as_str());
        }
    }
    None
}

/// Whether a widget takes children: panels, scroll views, buttons and toggles do; text, images and the
/// value widgets do not.
pub fn can_hold(e: &SceneEntity) -> bool {
    matches!(
        ui::kind_of(e),
        WidgetKind::Panel | WidgetKind::Scroll | WidgetKind::Button | WidgetKind::Toggle
    )
}

/// Which container a drop at `p` goes into: the deepest widget under the pointer that can hold
/// children (never the one being dragged or anything under it); `None` is the root.
pub fn drop_target<'a>(
    scene: &Scene,
    laid: &'a [Laid],
    p: [f32; 2],
    dragging: Option<&str>,
) -> Option<&'a str> {
    let mut best: Option<&Laid> = None;
    for l in laid {
        if !l.rect.contains(p) {
            continue;
        }
        let Some(e) = scene.get(&l.id) else { continue };
        if let Some(d) = dragging
            && (l.id == d || scene.is_ancestor(d, &l.id))
        {
            continue;
        }
        if can_hold(e) && best.is_none_or(|b| l.depth >= b.depth) {
            best = Some(l);
        }
    }
    best.map(|l| l.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUD: &str = r##"// The HUD.
(
    version: 1,
    role: Level,
    name: "HUD",
    entities: [
        ( id: "hud", name: "HUD", components: { "hud::Hud": () } ),
        ( id: "score", name: "Score", parent: "hud", components: {
            "UiWidget": ( kind: Text, class: "hud-score" ),
            "Text": ( "SCORE {score:000000}" ),
        } ),
        ( id: "play", name: "Play", parent: "hud", components: {
            "UiWidget": ( kind: Button, on_click: "play" ),
            "Node": ( width: Px(120.0) ), // wide
        } ),
    ],
)
"##;

    const THEME: &str = r##"// Look.
(
    tokens: { "cyan": "#b3f2ff", "size": 26.0 },
    classes: {
        "hud-score": ( color: "$cyan", font_size: "$size", position: "absolute", left: 24.0, top: 16.0 ),
        "button": ( padding: 8.0, hover: ( background: "$cyan" ) ),
    },
)
"##;

    fn doc(rel: &str, text: &str) -> Document {
        let kind = if rel.ends_with(".style.ron") {
            kinds::STYLE
        } else {
            kinds::UI
        };
        Document::new(rel.into(), Some(kind), text.into()).expect("a document")
    }

    fn read(d: &Document) -> Scene {
        scene::read(d).unwrap()
    }

    #[test]
    fn a_palette_widget_goes_under_a_parent_at_a_place() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        let a = add_widget(&mut d, WidgetKind::Panel, Some("hud"), Place::Last).unwrap();
        assert_eq!(a, "panel");
        let b = add_widget(
            &mut d,
            WidgetKind::Button,
            Some("panel"),
            Place::Before("score".into()),
        );
        // `score` is not under `panel`: it is placed before it among the file's entities, under panel
        assert!(b.is_ok());
        let s = read(&d);
        assert_eq!(s.get("button").unwrap().parent.as_deref(), Some("panel"));
        assert_eq!(
            s.get("button.label").unwrap().parent.as_deref(),
            Some("button")
        );
        // a second panel gets a fresh id
        let c = add_widget(&mut d, WidgetKind::Panel, None, Place::Last).unwrap();
        assert_eq!(c, "panel_2");
        // one undo step each
        assert!(d.undo());
        assert!(read(&d).get("panel2").is_none());
        assert!(d.undo());
        assert!(read(&d).get("button").is_none());
        // the comment of the file is still there
        assert!(d.text().starts_with("// The HUD."));
        // order among siblings: a widget put before `play` is listed before it
        let mut d = doc("ui/hud.ui.ron", HUD);
        add_widget(
            &mut d,
            WidgetKind::Text,
            Some("hud"),
            Place::Before("play".into()),
        )
        .unwrap();
        let s = read(&d);
        let kids: Vec<&str> = s
            .children(Some("hud"))
            .iter()
            .map(|&i| s.entities[i].id.as_str())
            .collect();
        assert_eq!(kids, ["score", "text", "play"]);
    }

    #[test]
    fn every_palette_widget_adds_and_reads_back() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        for k in PALETTE {
            let id = add_widget(&mut d, k, Some("hud"), Place::Last).unwrap();
            let s = read(&d);
            assert_eq!(ui::kind_of(s.get(&id).unwrap()), k, "{k:?}");
        }
        assert!(ui::problems(&read(&d)).is_empty());
    }

    #[test]
    fn local_values_and_their_origin() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        let sheet = StyleSheet::read(THEME).unwrap();
        let s = read(&d);
        // `score` gets `left` from its class; `play` has width of its own
        assert_eq!(
            origin(&s, &[&sheet], "score", "Node", "left"),
            Origin::Class("hud-score".into())
        );
        assert_eq!(
            origin(&s, &[&sheet], "play", "Node", "width"),
            Origin::Local
        );
        assert_eq!(
            origin(&s, &[&sheet], "play", "Node", "padding"),
            Origin::Class("button".into())
        );
        assert_eq!(
            origin(&s, &[&sheet], "play", "Node", "height"),
            Origin::Default
        );
        // a local override on `score` (it has no Node of its own yet)
        set_local(
            &mut d,
            "score",
            "Node",
            &["left"],
            &Size::px(40.0).to_val(),
            None,
        )
        .unwrap();
        let s = read(&d);
        assert_eq!(
            origin(&s, &[&sheet], "score", "Node", "left"),
            Origin::Local
        );
        let (st, probs) = styled(&s, &[&sheet]);
        assert!(probs.is_empty(), "{probs:?}");
        assert_eq!(
            Size::from_val(effective(&st, "score", "Node", "left").unwrap()),
            Some(Size::px(40.0)),
            "the widget's own value wins over the class"
        );
        // reset: the class shows again, and the empty component is gone
        assert!(reset_local(&mut d, "score", "Node", &["left"]).unwrap());
        assert!(read(&d).get("score").unwrap().component("Node").is_none());
        let (st, _) = styled(&read(&d), &[&sheet]);
        assert_eq!(
            Size::from_val(effective(&st, "score", "Node", "left").unwrap()),
            Some(Size::px(24.0))
        );
        assert!(!reset_local(&mut d, "score", "Node", &["left"]).unwrap());
        // undo puts the override back, then the file is the original again
        assert!(d.undo());
        assert_eq!(
            origin(&read(&d), &[&sheet], "score", "Node", "left"),
            Origin::Local
        );
        assert!(d.undo());
        assert_eq!(d.text(), HUD);
    }

    #[test]
    fn a_drag_of_a_new_field_is_one_undo_step() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        for (n, fin) in [(10.0, false), (20.0, false), (30.0, true)] {
            set_local(
                &mut d,
                "score",
                "Node",
                &["width"],
                &Size::px(n).to_val(),
                Some(fin),
            )
            .unwrap();
        }
        assert!(d.undo());
        assert_eq!(d.text(), HUD, "the whole drag was one step");
    }

    #[test]
    fn classes_are_set_and_removed_with_one_line_of_change() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        set_classes(&mut d, "score", &["hud-score".into(), "big".into()]).unwrap();
        assert!(d.text().contains("class: \"hud-score big\""));
        assert_eq!(
            classes_of(read(&d).get("score").unwrap()),
            ["hud-score", "big"]
        );
        set_classes(&mut d, "play", &["primary".into()]).unwrap();
        assert_eq!(classes_of(read(&d).get("play").unwrap()), ["primary"]);
        set_classes(&mut d, "play", &[]).unwrap();
        assert!(classes_of(read(&d).get("play").unwrap()).is_empty());
        set_classes(&mut d, "score", &[]).unwrap();
        assert!(!d.text().contains("class:"));
    }

    #[test]
    fn the_style_sheet_is_edited_line_by_line() {
        let mut d = doc("ui/theme.style.ron", THEME);
        edit_token(&mut d, "cyan", &Value::str("#00ffff")).unwrap();
        edit_token(&mut d, "gap", &Value::Float(6.0)).unwrap();
        edit_class(&mut d, "button", "padding", &Value::Float(12.0), None).unwrap();
        edit_class(&mut d, "button", "gap", &Value::str("$gap"), None).unwrap();
        edit_class(
            &mut d,
            "button",
            "hover.color",
            &Value::str("#ffffff"),
            None,
        )
        .unwrap();
        edit_class(&mut d, "card", "radius", &Value::Float(6.0), None).unwrap();
        let sheet = StyleSheet::read(d.text()).unwrap();
        assert_eq!(sheet.token("cyan"), Some(&Value::str("#00ffff")));
        assert!(sheet.token("gap").is_some());
        let p = sheet.props("button");
        let get = |k: &str| p.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.clone());
        assert_eq!(get("padding"), Some(Value::Float(12.0)));
        assert_eq!(get("gap"), Some(Value::Float(6.0)), "a token resolves");
        assert!(matches!(get("hover"), Some(Value::Struct(..))));
        assert!(sheet.classes.contains_key("card"));
        assert!(d.text().starts_with("// Look."), "the comment stays");
        remove_class_prop(&mut d, "button", "hover.color").unwrap();
        remove_class(&mut d, "card").unwrap();
        remove_token(&mut d, "gap").unwrap();
        let sheet = StyleSheet::read(d.text()).unwrap();
        assert!(!sheet.classes.contains_key("card"));
        assert!(sheet.token("gap").is_none());
        // a UI document is not a style sheet
        let mut u = doc("ui/hud.ui.ron", HUD);
        assert!(edit_token(&mut u, "x", &Value::Float(1.0)).is_err());
        // every edit undoes
        while d.undo() {}
        assert_eq!(d.text(), THEME);
    }

    #[test]
    fn props_read_write_and_reset_through_components() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        let sheet = StyleSheet::read(THEME).unwrap();
        set_prop(&mut d, "play", "padding", &Edges::all(6.0).to_style(), None).unwrap();
        set_prop(&mut d, "play", "direction", &Value::str("column"), None).unwrap();
        set_prop(&mut d, "play", "background", &Value::str("#112233"), None).unwrap();
        set_prop(&mut d, "play", "justify", &Value::str("between"), None).unwrap();
        set_prop(&mut d, "play", "gap", &Size::px(4.0).to_style(), None).unwrap();
        set_prop(&mut d, "play", "wrap", &Value::Bool(true), None).unwrap();
        set_prop(&mut d, "play", "radius", &Value::Float(5.0), None).unwrap();
        let s = read(&d);
        let e = s.get("play").unwrap();
        assert_eq!(read_prop(e, "padding"), Some(Value::Float(6.0)));
        assert_eq!(read_prop(e, "direction"), Some(Value::str("column")));
        assert_eq!(read_prop(e, "background"), Some(Value::str("#112233")));
        assert_eq!(read_prop(e, "justify"), Some(Value::str("between")));
        assert_eq!(read_prop(e, "gap"), Some(Value::Float(4.0)));
        assert_eq!(read_prop(e, "wrap"), Some(Value::Bool(true)));
        assert_eq!(read_prop(e, "radius"), Some(Value::Float(5.0)));
        assert_eq!(read_prop(e, "width"), Some(Value::Float(120.0)));
        assert_eq!(prop_origin(&s, &[&sheet], "play", "padding"), Origin::Local);
        assert_eq!(prop_origin(&s, &[&sheet], "play", "width"), Origin::Local);
        assert_eq!(
            prop_origin(&s, &[&sheet], "play", "height"),
            Origin::Default
        );
        assert!(reset_prop(&mut d, "play", "padding").unwrap());
        assert_eq!(
            prop_origin(&read(&d), &[&sheet], "play", "padding"),
            Origin::Class("button".into()),
            "the class's value shows again"
        );
        assert!(reset_prop(&mut d, "play", "background").unwrap());
        assert!(
            read(&d)
                .get("play")
                .unwrap()
                .component("BackgroundColor")
                .is_none()
        );
        assert!(set_prop(&mut d, "play", "nonsense", &Value::Float(1.0), None).is_err());
        assert!(set_prop(&mut d, "play", "direction", &Value::str("diagonal"), None).is_err());
        // the other widgets' lines did not move
        assert!(d.text().contains("class: \"hud-score\""));
    }

    #[test]
    fn sizes_and_edges_round_trip_both_ways() {
        for s in [
            Size::AUTO,
            Size::px(12.5),
            Size {
                mode: SizeMode::Percent,
                n: 50.0,
            },
        ] {
            assert_eq!(Size::from_val(&s.to_val()), Some(s));
            assert_eq!(Size::from_style(&s.to_style()), Some(s));
        }
        assert_eq!(
            Size::from_val(&Value::parse("Px(8.0)").unwrap()),
            Some(Size::px(8.0))
        );
        assert_eq!(Size::from_val(&Value::parse("Vw(8.0)").unwrap()), None);
        let e = Edges {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        };
        assert_eq!(Edges::from_val(&e.to_val()), Some(e));
        assert_eq!(Edges::from_style(&e.to_style()), Some(e));
        assert_eq!(Edges::all(8.0).to_style(), Value::Float(8.0));
        assert_eq!(
            Edges::from_style(&Value::parse("[4.0, 8.0]").unwrap()),
            Some(Edges {
                top: 4.0,
                right: 8.0,
                bottom: 4.0,
                left: 8.0
            })
        );
    }

    #[test]
    fn the_controller_methods_and_the_stub() {
        let src = "use ecs::{@behaviour, @on}\n\n@behaviour\nstruct Pause {\n    var score: int = 0\n}\n\nimpl Pause {\n    @on(update)\n    fn tick(var self, dt: float) {\n    }\n\n    fn resume(var self) {\n    }\n\n    fn with_arg(var self, n: int) {\n    }\n}\n";
        let (methods, fields) = read_controller(src, "Pause");
        assert_eq!(
            methods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["resume"],
            "a hook and a method with arguments are not events"
        );
        assert_eq!(fields, [("score".to_string(), "int".to_string())]);
        let c = Controller {
            behaviour: Some("pause::Pause".into()),
            methods,
            ..Controller::default()
        };
        assert!(check_method(&c, "resume").is_ok());
        assert!(check_method(&c, "").is_ok());
        assert!(check_method(&c, "quit").is_err());
        assert!(check_method(&Controller::default(), "quit").is_err());
        let (text, line) = add_method_stub(src, "Pause", "quit");
        let (m2, _) = read_controller(&text, "Pause");
        assert!(m2.iter().any(|m| m.name == "quit"), "{text}");
        assert_eq!(
            text.lines().nth(line - 1).map(str::trim),
            Some("fn quit(var self) {"),
            "{text}"
        );
        // no impl block yet: a new one
        let (text, line) = add_method_stub("@behaviour\nstruct A {\n}\n", "A", "go");
        assert!(read_controller(&text, "A").0.iter().any(|m| m.name == "go"));
        assert_eq!(
            text.lines().nth(line - 1).map(str::trim),
            Some("fn go(var self) {")
        );
    }

    #[test]
    fn sample_data_renders_bindings() {
        let s = SampleData::parse("score=1200, name = Ana");
        assert_eq!(s.render("SCORE {score:000000} {name}"), "SCORE 001200 Ana");
        assert_eq!(s.render("{lives}"), "?lives");
        assert_eq!(s.render("no binding"), "no binding");
        let d = doc("ui/hud.ui.ron", HUD);
        assert_eq!(
            binding_vars(&read(&d)),
            [("score".to_string(), "score".to_string())]
        );
    }

    #[test]
    fn the_canvas_maps_zooms_and_fits() {
        let mut c = Canvas::sized(1920, 1080);
        c.fit([960.0, 600.0]);
        let p = [100.0, 50.0];
        let back = c.to_doc(c.to_screen(p));
        assert!((back[0] - p[0]).abs() < 1e-3 && (back[1] - p[1]).abs() < 1e-3);
        let at = [300.0, 200.0];
        let before = c.to_doc(at);
        c.zoom_at(at, 2.0);
        let after = c.to_doc(at);
        assert!(
            (before[0] - after[0]).abs() < 1e-3,
            "the point under the pointer stays"
        );
        c.zoom_at(at, 1000.0);
        assert_eq!(c.zoom, Canvas::ZOOM.1);
        assert_eq!(Canvas::sized(99999, 0).w, MAX_SIDE);
        assert_eq!(
            Canvas::sized(1000, 500).safe_area(),
            [50.0, 25.0, 900.0, 450.0]
        );
    }

    #[test]
    fn hit_tests_resize_and_edge_drags() {
        let laid = vec![
            Laid {
                id: "a".into(),
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: 100.0,
                },
                depth: 0,
            },
            Laid {
                id: "b".into(),
                rect: Rect {
                    x: 10.0,
                    y: 10.0,
                    w: 30.0,
                    h: 30.0,
                },
                depth: 1,
            },
        ];
        assert_eq!(hit_test(&laid, [20.0, 20.0]), Some("b"));
        assert_eq!(hit_test(&laid, [80.0, 80.0]), Some("a"));
        assert_eq!(hit_test(&laid, [150.0, 5.0]), None);
        let r = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 50.0,
        };
        assert_eq!(resize(r, Handle::SE, [10.0, 5.0], true), (110.0, 55.0));
        assert_eq!(resize(r, Handle::W, [10.0, 99.0], true), (90.0, 50.0));
        assert_eq!(resize(r, Handle::NW, [200.0, 200.0], false), (1.0, 1.0));
        assert_eq!(Handle::E.at(r), [100.0, 25.0]);
        let e = drag_edge(Edges::all(8.0), Side::Left, 4.4, true);
        assert_eq!(e.left, 12.0);
        assert_eq!(drag_edge(e, Side::Top, -100.0, true).top, 0.0);
        let kids = vec![
            (
                "x".to_string(),
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 40.0,
                    h: 20.0,
                },
            ),
            (
                "y".to_string(),
                Rect {
                    x: 40.0,
                    y: 0.0,
                    w: 40.0,
                    h: 20.0,
                },
            ),
        ];
        assert_eq!(drop_before(&kids, true, [10.0, 5.0]), Some("x"));
        assert_eq!(drop_before(&kids, true, [50.0, 5.0]), Some("y"));
        assert_eq!(drop_before(&kids, true, [79.0, 5.0]), None);
    }

    #[test]
    fn drops_go_into_the_deepest_container_and_never_into_themselves() {
        let d = doc("ui/hud.ui.ron", HUD);
        let mut d2 = doc("ui/hud.ui.ron", HUD);
        let p = add_widget(&mut d2, WidgetKind::Panel, Some("hud"), Place::Last).unwrap();
        let s = read(&d2);
        let laid = vec![
            Laid {
                id: p.clone(),
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: 100.0,
                },
                depth: 0,
            },
            Laid {
                id: "score".into(),
                rect: Rect {
                    x: 10.0,
                    y: 10.0,
                    w: 30.0,
                    h: 30.0,
                },
                depth: 1,
            },
        ];
        // text cannot hold children: the drop goes to the panel under it
        assert_eq!(drop_target(&s, &laid, [20.0, 20.0], None), Some(p.as_str()));
        // the panel cannot go into itself
        assert_eq!(drop_target(&s, &laid, [20.0, 20.0], Some(p.as_str())), None);
        let _ = d;
    }

    #[test]
    fn prefabs_are_told_from_screens() {
        assert!(is_prefab_text(
            "(version: 1, role: Prefab, name: \"Card\", entities: [(id: \"c\", name: \"c\")])"
        ));
        assert!(!is_prefab_text(HUD));
        let mut d = doc("ui/hud.ui.ron", HUD);
        let id = add_prefab(&mut d, "ui/card.ui.ron", Some("hud"), Place::Last).unwrap();
        assert_eq!(id, "card");
        let s = read(&d);
        assert_eq!(
            s.get("card").unwrap().instance.as_ref().unwrap().of,
            "ui/card.ui.ron"
        );
    }

    // ---- I9: grid tracks, anchors, multi-edit, align and distribute ------------------------------------

    #[test]
    fn grid_tracks_are_written_as_bevy_reads_them_and_read_back() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        let tracks = tracks_value(&[
            Track::px(200.0),
            Track::fr(1.0),
            Track::AUTO,
            Track::fr(2.0),
        ]);
        set_prop(&mut d, "hud", "columns", &tracks, None).unwrap();
        set_prop(
            &mut d,
            "hud",
            "rows",
            &Value::List(vec![Value::str("minmax(40px, 1fr)"), Value::str("30%")]),
            None,
        )
        .unwrap();
        let text = d.text().to_string();
        assert!(
            text.contains("grid_template_columns: [(repetition: Count(1), tracks: [(min_sizing_function: Px(200.0), max_sizing_function: Px(200.0))]),"),
            "{text}"
        );
        assert!(text.contains("grid_template_rows"), "{text}");
        assert!(text.contains("display: Grid"), "a grid needs display: Grid");
        let sc = read(&d);
        let e = sc.get("hud").unwrap();
        let cols = read_prop(e, "columns").unwrap();
        assert_eq!(
            tracks_of(&cols),
            vec![
                Track::px(200.0),
                Track::fr(1.0),
                Track::AUTO,
                Track::fr(2.0)
            ]
        );
        let rows = tracks_of(&read_prop(e, "rows").unwrap());
        assert_eq!(
            rows,
            vec![
                Track::minmax(Sizing::Px(40.0), Sizing::Fr(1.0)),
                Track {
                    min: Sizing::Percent(30.0),
                    max: Sizing::Percent(30.0)
                }
            ]
        );
        // a number is that many equal `1fr` columns
        set_prop(&mut d, "hud", "columns", &Value::Float(3.0), None).unwrap();
        let cols = tracks_of(&read_prop(read(&d).get("hud").unwrap(), "columns").unwrap());
        assert_eq!(cols, vec![Track::fr(1.0); 3]);
        // a `fr` minimum is not a thing
        assert!(Track::parse("minmax(1fr, 2fr)").is_none());
        assert!(
            set_prop(
                &mut d,
                "hud",
                "columns",
                &Value::List(vec![Value::str("wide")]),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn an_anchor_is_one_undo_step_and_reads_back() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        let before = d.text().to_string();
        for a in Anchor::ALL {
            set_anchor(&mut d, &["play".to_string()], a, 12.0, &[]).unwrap();
            let sc = read(&d);
            let (styled, _) = styled(&sc, &[]);
            assert_eq!(
                anchor_of(styled.get("play").unwrap()),
                Some(a),
                "{a:?}: {}",
                d.text()
            );
        }
        set_anchor(&mut d, &["play".to_string()], Anchor::BottomRight, 8.0, &[]).unwrap();
        let sc = read(&d);
        let e = sc.get("play").unwrap();
        assert_eq!(read_prop(e, "right"), Some(Value::Float(8.0)));
        assert_eq!(read_prop(e, "bottom"), Some(Value::Float(8.0)));
        assert_eq!(read_prop(e, "left"), Some(Value::str("auto")));
        // centre: both insets auto, justify and align self centre
        set_anchor(&mut d, &["play".to_string()], Anchor::Center, 0.0, &[]).unwrap();
        let sc = read(&d);
        assert_eq!(
            read_prop(sc.get("play").unwrap(), "justify_self"),
            Some(Value::str("center"))
        );
        assert!(d.undo(), "one step undoes the whole anchor");
        let sc = read(&d);
        assert_eq!(
            anchor_of(sc.get("play").unwrap()),
            Some(Anchor::BottomRight)
        );
        let _ = before;
    }

    #[test]
    fn one_edit_sets_a_prop_of_every_selected_widget_in_one_undo_step() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        let ids = vec!["score".to_string(), "play".to_string()];
        set_prop_many(&mut d, &ids, "background", &Value::str("#102030"), None).unwrap();
        let sc = read(&d);
        for id in &ids {
            assert_eq!(
                read_prop(sc.get(id).unwrap(), "background"),
                Some(Value::str("#102030")),
                "{id}"
            );
        }
        assert!(d.undo());
        let sc = read(&d);
        for id in &ids {
            assert_eq!(read_prop(sc.get(id).unwrap(), "background"), None, "{id}");
        }
        // a drag over several widgets is one step too
        set_prop_many(&mut d, &ids, "radius", &Value::Float(2.0), Some(false)).unwrap();
        set_prop_many(&mut d, &ids, "radius", &Value::Float(6.0), Some(true)).unwrap();
        assert!(d.undo());
        let sc = read(&d);
        assert_eq!(read_prop(sc.get("play").unwrap(), "radius"), None);
        // and taking the value away
        set_prop_many(&mut d, &ids, "gap", &Size::px(4.0).to_style(), None).unwrap();
        assert_eq!(reset_prop_many(&mut d, &ids, "gap").unwrap(), 2);
    }

    fn placed(id: &str, x: f32, y: f32, w: f32, h: f32) -> Placed {
        Placed {
            id: id.into(),
            rect: Rect { x, y, w, h },
            origin: [100.0, 50.0],
            absolute: true,
            stretch: (false, false),
        }
    }

    #[test]
    fn align_and_distribute_move_absolute_widgets_only() {
        let a = placed("a", 120.0, 70.0, 40.0, 20.0);
        let b = placed("b", 300.0, 200.0, 100.0, 60.0);
        let c = placed("c", 200.0, 120.0, 20.0, 20.0);
        let items = [a.clone(), b.clone(), c.clone()];
        let left = |m: &[Move], id: &str| m.iter().find(|m| m.id == id).unwrap().left.unwrap();
        let top = |m: &[Move], id: &str| m.iter().find(|m| m.id == id).unwrap().top.unwrap();
        // left edges to the leftmost (x = 120 on the canvas; the parent starts at 100)
        let m = align_moves(&items, AlignTo::Left).unwrap();
        assert!(["a", "b", "c"].iter().all(|i| left(&m, i) == 20.0));
        let m = align_moves(&items, AlignTo::Right).unwrap();
        assert_eq!(
            left(&m, "b"),
            300.0 - 100.0,
            "b already ends at the right edge (400)"
        );
        assert_eq!(left(&m, "a"), 400.0 - 40.0 - 100.0);
        let m = align_moves(&items, AlignTo::HCenter).unwrap();
        assert_eq!(left(&m, "c"), 260.0 - 10.0 - 100.0);
        let m = align_moves(&items, AlignTo::Top).unwrap();
        assert!(["a", "b", "c"].iter().all(|i| top(&m, i) == 20.0));
        let m = align_moves(&items, AlignTo::Bottom).unwrap();
        assert_eq!(top(&m, "a"), 260.0 - 20.0 - 50.0);
        let m = align_moves(&items, AlignTo::VCenter).unwrap();
        assert_eq!(top(&m, "b"), 165.0 - 30.0 - 50.0);
        // distribute: a (120..160) and b (300..400) stay, c goes in the middle with equal gaps
        let m = distribute_moves(&items, true).unwrap();
        assert_eq!(left(&m, "a"), 20.0);
        assert_eq!(left(&m, "b"), 200.0);
        // total 160 wide, span 280: two gaps of 60
        assert_eq!(left(&m, "c"), 20.0 + 40.0 + 60.0);
        let m = distribute_moves(&items, false).unwrap();
        assert_eq!(top(&m, "a"), 20.0);
        // too few
        assert!(align_moves(&items[..1], AlignTo::Left).is_err());
        assert!(distribute_moves(&items[..2], true).is_err());
        // a widget its parent lays out is refused, and says how to fix it
        let mut flow = c.clone();
        flow.absolute = false;
        let err = align_moves(&[a, b, flow], AlignTo::Left).unwrap_err();
        assert!(err.contains("anchor"), "{err}");
    }

    #[test]
    fn align_writes_left_and_top_in_one_undo_step() {
        let mut d = doc("ui/hud.ui.ron", HUD);
        let ids = vec!["score".to_string(), "play".to_string()];
        set_prop_many(&mut d, &ids, "position", &Value::str("absolute"), None).unwrap();
        let moves = vec![
            Move {
                id: "score".into(),
                left: Some(10.0),
                top: None,
                width: None,
                height: None,
            },
            Move {
                id: "play".into(),
                left: Some(10.0),
                top: Some(40.5),
                width: Some(80.0),
                height: None,
            },
        ];
        apply_moves(&mut d, &moves, "Align left").unwrap();
        let sc = read(&d);
        assert_eq!(
            read_prop(sc.get("play").unwrap(), "left"),
            Some(Value::Float(10.0))
        );
        assert_eq!(
            read_prop(sc.get("play").unwrap(), "top"),
            Some(Value::Float(40.5))
        );
        assert!(d.undo());
        let sc = read(&d);
        assert_eq!(read_prop(sc.get("play").unwrap(), "left"), None);
    }
}
