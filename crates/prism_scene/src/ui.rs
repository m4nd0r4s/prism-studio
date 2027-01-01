//! UI documents (G3+U1): `.ui.ron` and `.style.ron`.
//!
//! A **UI document** is a scene that holds only Bevy UI nodes (`Node`, `Text`, `BackgroundColor`, ...)
//! and the widget components of this module. It is the same file format as a `.scene.ron` (prefabs,
//! overrides, variants, `parent:`), so a UI prefab is a widget, Properties and undo work on it, and the
//! same loader and spawner read it. What this module adds, all of it pure Rust (no Bevy), so the UI-less
//! crates and the Gobo language server's generators can use it:
//!
//! | | |
//! |---|---|
//! | [`WidgetKind`], [`widgets`], [`controller`] | what a document's entities are, their ids, and the behaviour on its root |
//! | [`problems`] | components a UI document should not hold (a mesh, a light) |
//! | [`Template`] | `"Score: {score:06}"`: the text of a binding, with its variables and format specs |
//! | [`StyleSheet`] | a `.style.ron`: tokens (colours, sizes) and classes, applied to a flat scene before it is spawned |
//! | [`Builder`] | the declarative builder (`column`, `row`, `text`, `button`, ...) that makes the same [`Scene`] a file would |
//!
//! **The root.** The first entity of a document with no `parent:` is its *root*. When a game spawns the
//! document, the root is the full-screen node the document is drawn in; the root's components (its
//! `Node`, and a controller behaviour such as `"hud::Hud": ()`) are put on that node, so the controller
//! lives as long as the UI does and keeps its state when the file is reloaded.
//!
//! **Widgets** are entities with a [`UI_WIDGET`] component (`"UiWidget": (kind: Button, class: "primary",
//! on_click: "start")`) and the state component of their kind (`UiSlider`, `UiToggle`, ...). The
//! game-side crate (`bevy_gobo_ui`) turns them into working buttons and sliders; the Studio edits them
//! like any component.

use crate::sdm::{ComponentData, Role, Scene, SceneEntity};
use crate::value::Value;
use std::collections::BTreeMap;

/// The extension of a UI document.
pub const UI_EXT: &str = ".ui.ron";
/// The extension of a style sheet.
pub const STYLE_EXT: &str = ".style.ron";
/// The component every widget carries.
pub const UI_WIDGET: &str = "UiWidget";

/// Is this path a UI document?
pub fn is_ui(path: &str) -> bool {
    path.ends_with(UI_EXT)
}

/// Is this path a style sheet?
pub fn is_style(path: &str) -> bool {
    path.ends_with(STYLE_EXT)
}

/// What a UI document may hold besides a controller behaviour (a type name with `::`).
pub const UI_COMPONENTS: &[&str] = &[
    // Bevy UI
    "Node",
    "Text",
    "TextFont",
    "TextColor",
    "TextLayout",
    "TextShadow",
    "LineHeight",
    "ImageNode",
    "BackgroundColor",
    "BorderColor",
    "BoxShadow",
    "Outline",
    "ZIndex",
    "GlobalZIndex",
    "ScrollPosition",
    "FocusPolicy",
    "UiTransform",
    "Label",
    // the general entity kit
    "Name",
    "Visibility",
    "Transform",
    "Disabled",
    // this module's
    "UiWidget",
    "UiSlider",
    "UiToggle",
    "UiProgress",
    "UiTextInput",
    "UiList",
    "UiStates",
];

/// What a widget is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    /// A box (`column`, `row`, `stack`, `grid` are panels with a layout).
    #[default]
    Panel,
    /// A piece of text.
    Text,
    /// A clickable box with a label.
    Button,
    /// A picture.
    Image,
    /// A draggable value in a range.
    Slider,
    /// An on/off switch.
    Toggle,
    /// A bar that shows a fraction.
    Progress,
    /// A column of text rows.
    List,
    /// A line of editable text.
    TextInput,
    /// A box whose content scrolls.
    Scroll,
}

impl WidgetKind {
    /// Every kind, in the palette's order.
    pub const ALL: [WidgetKind; 10] = [
        WidgetKind::Panel,
        WidgetKind::Text,
        WidgetKind::Button,
        WidgetKind::Image,
        WidgetKind::Slider,
        WidgetKind::Toggle,
        WidgetKind::Progress,
        WidgetKind::List,
        WidgetKind::TextInput,
        WidgetKind::Scroll,
    ];

    /// The name in the file (`Button`).
    pub fn name(self) -> &'static str {
        match self {
            WidgetKind::Panel => "Panel",
            WidgetKind::Text => "Text",
            WidgetKind::Button => "Button",
            WidgetKind::Image => "Image",
            WidgetKind::Slider => "Slider",
            WidgetKind::Toggle => "Toggle",
            WidgetKind::Progress => "Progress",
            WidgetKind::List => "List",
            WidgetKind::TextInput => "TextInput",
            WidgetKind::Scroll => "Scroll",
        }
    }

    /// The kind with this name (`Button`, case as in the file).
    pub fn from_name(n: &str) -> Option<WidgetKind> {
        WidgetKind::ALL.into_iter().find(|k| k.name() == n)
    }

    /// The implicit style class of the kind (`button`): a theme styles every widget of a kind with
    /// the class of that name.
    pub fn class(self) -> &'static str {
        match self {
            WidgetKind::Panel => "panel",
            WidgetKind::Text => "text",
            WidgetKind::Button => "button",
            WidgetKind::Image => "image",
            WidgetKind::Slider => "slider",
            WidgetKind::Toggle => "toggle",
            WidgetKind::Progress => "progress",
            WidgetKind::List => "list",
            WidgetKind::TextInput => "text_input",
            WidgetKind::Scroll => "scroll",
        }
    }
}

/// One entity of a UI document, as the typed interface and the Hierarchy list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetInfo {
    /// The entity's id (what `@node("play")` names).
    pub id: String,
    /// What it is.
    pub kind: WidgetKind,
    /// Its style class, as written.
    pub class: String,
    /// The controller method of `on_click`.
    pub on_click: String,
    /// The controller method of `on_change`.
    pub on_change: String,
}

/// The widget kind an entity is: its `UiWidget.kind`, else what its components say.
pub fn kind_of(e: &SceneEntity) -> WidgetKind {
    if let Some(k) = e
        .component(UI_WIDGET)
        .and_then(|c| c.value.field("kind"))
        .and_then(|v| match v {
            Value::Ident(n) => WidgetKind::from_name(n),
            _ => None,
        })
    {
        return k;
    }
    if e.component("Text").is_some() {
        WidgetKind::Text
    } else if e.component("ImageNode").is_some() {
        WidgetKind::Image
    } else {
        WidgetKind::Panel
    }
}

fn text_field(e: &SceneEntity, name: &str) -> String {
    e.component(UI_WIDGET)
        .and_then(|c| c.value.field(name))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Every entity of the (flat) document: id, kind, class and the controller methods it names.
pub fn widgets(scene: &Scene) -> Vec<WidgetInfo> {
    scene
        .entities
        .iter()
        .map(|e| WidgetInfo {
            id: e.id.clone(),
            kind: kind_of(e),
            class: text_field(e, "class"),
            on_click: text_field(e, "on_click"),
            on_change: text_field(e, "on_change"),
        })
        .collect()
}

/// The root of the document: its first entity with no parent.
pub fn root_of(scene: &Scene) -> Option<&SceneEntity> {
    scene
        .entities
        .iter()
        .find(|e| e.parent.as_deref().is_none_or(str::is_empty))
}

/// The controller behaviour of the document: the component of the root whose type has a `::`
/// (`hud::Hud`). `(behaviour, its value)`.
pub fn controller(scene: &Scene) -> Option<(&str, &Value)> {
    root_of(scene)?
        .components
        .iter()
        .find(|c| c.ty.contains("::"))
        .map(|c| (c.ty.as_str(), &c.value))
}

/// Components a UI document holds that are not UI (a mesh, a light): each one is a message like
/// `` `box` has `PointLight`, which is not a UI component ``.
pub fn problems(scene: &Scene) -> Vec<String> {
    let mut out = Vec::new();
    for e in &scene.entities {
        for c in &e.components {
            if c.ty.contains("::") {
                continue;
            }
            let short = c.ty.rsplit("::").next().unwrap_or(&c.ty);
            if !UI_COMPONENTS.contains(&short) {
                out.push(format!(
                    "`{}` has `{}`, which is not a UI component",
                    e.id, c.ty
                ));
            }
        }
    }
    out
}

// ---- text templates (bindings) ------------------------------------------------------------------

/// A value a binding shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// An `int`.
    Int(i64),
    /// A `float`.
    Float(f64),
    /// A `bool`.
    Bool(bool),
    /// A `string`.
    Str(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Seg {
    Lit(String),
    Var { path: String, spec: Spec },
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Spec {
    fill: Option<char>,
    /// 0 default, 1 left, 2 right, 3 centre
    align: u8,
    plus: bool,
    zero: bool,
    width: usize,
    prec: Option<usize>,
}

impl Spec {
    /// The same syntax the language's `"{x:spec}"` has: `0.0`, `000`, `.2`, `>8`, `*^9`, `+`, `04`.
    fn parse(s: &str) -> Option<Spec> {
        let mut sp = Spec::default();
        if s.is_empty() {
            return Some(sp);
        }
        if s.starts_with('0')
            && s.chars().all(|c| c == '0' || c == '.')
            && s.matches('.').count() <= 1
        {
            let (int, frac) = s.split_once('.').unwrap_or((s, ""));
            if s.contains('.') && frac.is_empty() {
                return None;
            }
            sp.zero = true;
            sp.width = int.len();
            sp.prec = s.contains('.').then_some(frac.len());
            return Some(sp);
        }
        let c: Vec<char> = s.chars().collect();
        let align = |ch: char| match ch {
            '<' => Some(1),
            '>' => Some(2),
            '^' => Some(3),
            _ => None,
        };
        let mut i = 0;
        if c.len() >= 2 && align(c[1]).is_some() {
            sp.fill = Some(c[0]);
            sp.align = align(c[1])?;
            i = 2;
        } else if !c.is_empty() && align(c[0]).is_some() {
            sp.align = align(c[0])?;
            i = 1;
        }
        if c.get(i) == Some(&'+') {
            sp.plus = true;
            i += 1;
        }
        if c.get(i) == Some(&'0') {
            sp.zero = true;
            i += 1;
        }
        let digits = |i: &mut usize| {
            let start = *i;
            while c.get(*i).is_some_and(char::is_ascii_digit) {
                *i += 1;
            }
            (*i > start).then(|| {
                c[start..*i]
                    .iter()
                    .collect::<String>()
                    .parse::<usize>()
                    .ok()
            })
        };
        if let Some(w) = digits(&mut i) {
            sp.width = w?.min(1000);
        }
        if c.get(i) == Some(&'.') {
            i += 1;
            sp.prec = Some(digits(&mut i)??.min(30));
        }
        (i == c.len()).then_some(sp)
    }

    fn apply(&self, v: &Shown) -> String {
        let numeric = matches!(v, Shown::Int(_) | Shown::Float(_));
        let mut body = match v {
            Shown::Int(i) => i.to_string(),
            Shown::Float(f) => match self.prec {
                Some(p) => format!("{f:.p$}"),
                None => {
                    let s = format!("{f}");
                    if s.contains('.') || s.contains("inf") || s.contains("NaN") {
                        s
                    } else {
                        format!("{s}.0")
                    }
                }
            },
            Shown::Bool(b) => b.to_string(),
            Shown::Str(s) => s.clone(),
        };
        if self.plus && numeric && !body.starts_with('-') {
            body.insert(0, '+');
        }
        let len = body.chars().count();
        if len >= self.width {
            return body;
        }
        let pad = self.width - len;
        if self.zero && numeric && self.fill.is_none() {
            let (sign, digits) = match body.chars().next() {
                Some(c @ ('-' | '+')) => (c.to_string(), body[1..].to_string()),
                _ => (String::new(), body.clone()),
            };
            return format!("{sign}{}{digits}", "0".repeat(pad));
        }
        let fill = self.fill.unwrap_or(' ');
        let align = match self.align {
            0 if numeric => 2,
            0 => 1,
            a => a,
        };
        let f = |n: usize| fill.to_string().repeat(n);
        match align {
            1 => format!("{body}{}", f(pad)),
            2 => format!("{}{body}", f(pad)),
            _ => format!("{}{body}{}", f(pad / 2), f(pad - pad / 2)),
        }
    }
}

/// A text with `{name}` and `{name:spec}` in it, ready to be shown with values: the text of a binding.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    segs: Vec<Seg>,
}

impl Template {
    /// Reads `text`; `None` when it has no `{variable}` (a plain text is not a binding). A brace that
    /// does not hold a name (`{ 1 }`) stays text; `\{` is a literal brace.
    pub fn parse(text: &str) -> Option<Template> {
        let mut segs = Vec::new();
        let mut lit = String::new();
        let mut it = text.char_indices().peekable();
        let mut any = false;
        while let Some((i, c)) = it.next() {
            match c {
                '\\' if matches!(it.peek(), Some((_, '{' | '}'))) => {
                    lit.push(it.next().map(|(_, c)| c).unwrap_or('{'));
                }
                '{' => {
                    let rest = &text[i + 1..];
                    let Some(end) = rest.find('}') else {
                        lit.push(c);
                        continue;
                    };
                    let inner = &rest[..end];
                    let (path, spec) = inner.split_once(':').unwrap_or((inner, ""));
                    let ok = !path.is_empty()
                        && path
                            .chars()
                            .all(|c| c.is_alphanumeric() || c == '_' || c == '.');
                    match (ok, Spec::parse(spec)) {
                        (true, Some(spec)) => {
                            if !lit.is_empty() {
                                segs.push(Seg::Lit(std::mem::take(&mut lit)));
                            }
                            segs.push(Seg::Var {
                                path: path.to_string(),
                                spec,
                            });
                            any = true;
                            for _ in 0..inner.chars().count() + 1 {
                                it.next();
                            }
                        }
                        _ => lit.push(c),
                    }
                }
                c => lit.push(c),
            }
        }
        if !lit.is_empty() {
            segs.push(Seg::Lit(lit));
        }
        any.then_some(Template { segs })
    }

    /// The variables the text names, in order (`score`, `player.hp`).
    pub fn vars(&self) -> impl Iterator<Item = &str> {
        self.segs.iter().filter_map(|s| match s {
            Seg::Var { path, .. } => Some(path.as_str()),
            Seg::Lit(_) => None,
        })
    }

    /// The text with every variable asked of `get` (a variable it does not know shows as `?name`).
    pub fn render(&self, mut get: impl FnMut(&str) -> Option<Shown>) -> String {
        let mut out = String::new();
        for s in &self.segs {
            match s {
                Seg::Lit(t) => out.push_str(t),
                Seg::Var { path, spec } => match get(path) {
                    Some(v) => out.push_str(&spec.apply(&v)),
                    None => {
                        out.push('?');
                        out.push_str(path);
                    }
                },
            }
        }
        out
    }
}

// ---- colours and sizes --------------------------------------------------------------------------

/// A colour as the style sheet writes it: `#rgb`, `#rrggbb`, `#rrggbbaa`, a few names, or `[r, g, b]`
/// / `[r, g, b, a]` in 0..1. Returns sRGB `[r, g, b, a]`.
pub fn color_of(v: &Value) -> Option<[f32; 4]> {
    match v {
        Value::Str(s) => {
            let s = s.trim();
            if let Some(h) = s.strip_prefix('#') {
                let hex = |a: &str| u8::from_str_radix(a, 16).ok().map(|n| f32::from(n) / 255.0);
                return match h.len() {
                    3 => {
                        let c = |i: usize| hex(&h[i..=i].repeat(2));
                        Some([c(0)?, c(1)?, c(2)?, 1.0])
                    }
                    6 => Some([hex(&h[0..2])?, hex(&h[2..4])?, hex(&h[4..6])?, 1.0]),
                    8 => Some([
                        hex(&h[0..2])?,
                        hex(&h[2..4])?,
                        hex(&h[4..6])?,
                        hex(&h[6..8])?,
                    ]),
                    _ => None,
                };
            }
            match s {
                "white" => Some([1.0, 1.0, 1.0, 1.0]),
                "black" => Some([0.0, 0.0, 0.0, 1.0]),
                "transparent" | "none" => Some([0.0, 0.0, 0.0, 0.0]),
                _ => None,
            }
        }
        Value::List(l) | Value::Tuple(None, l) if l.len() == 3 || l.len() == 4 => {
            let f = |i: usize| l.get(i).and_then(Value::as_f64).map(|x| x as f32);
            Some([f(0)?, f(1)?, f(2)?, f(3).unwrap_or(1.0)])
        }
        _ => None,
    }
}

fn color_ron(c: [f32; 4]) -> String {
    format!(
        "Srgba((red: {:?}, green: {:?}, blue: {:?}, alpha: {:?}))",
        c[0], c[1], c[2], c[3]
    )
}

// ---- grid tracks ----------------------------------------------------------------------------------

/// How one end of a grid track is sized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sizing {
    /// A fixed number of pixels.
    Px(f32),
    /// A percentage of the grid.
    Percent(f32),
    /// A share of the free space (`fr`; only the maximum of a track).
    Fr(f32),
    /// The layout decides.
    Auto,
    /// As small as the content gets.
    MinContent,
    /// As big as the content wants.
    MaxContent,
}

impl Sizing {
    fn text(self) -> String {
        let n = |v: f32| {
            if v.fract() == 0.0 {
                format!("{}", v as i64)
            } else {
                format!("{v}")
            }
        };
        match self {
            Sizing::Px(v) => format!("{}px", n(v)),
            Sizing::Percent(v) => format!("{}%", n(v)),
            Sizing::Fr(v) => format!("{}fr", n(v)),
            Sizing::Auto => "auto".into(),
            Sizing::MinContent => "min-content".into(),
            Sizing::MaxContent => "max-content".into(),
        }
    }

    fn parse(s: &str) -> Option<Sizing> {
        let s = s.trim();
        Some(match s {
            "auto" => Sizing::Auto,
            "min-content" => Sizing::MinContent,
            "max-content" => Sizing::MaxContent,
            _ => {
                if let Some(n) = s.strip_suffix("fr") {
                    Sizing::Fr(n.trim().parse().ok()?)
                } else if let Some(n) = s.strip_suffix('%') {
                    Sizing::Percent(n.trim().parse().ok()?)
                } else {
                    Sizing::Px(s.trim_end_matches("px").trim().parse().ok()?)
                }
            }
        })
    }

    /// The name and number of a Bevy sizing function (`Px(12.0)`, `Fraction(1.0)`, `Auto`).
    fn ron(self, max: bool) -> Option<String> {
        Some(match self {
            Sizing::Px(v) => format!("Px({v:?})"),
            Sizing::Percent(v) => format!("Percent({v:?})"),
            Sizing::Fr(v) if max => format!("Fraction({v:?})"),
            Sizing::Fr(_) => return None,
            Sizing::Auto => "Auto".into(),
            Sizing::MinContent => "MinContent".into(),
            Sizing::MaxContent => "MaxContent".into(),
        })
    }

    fn from_value(v: &Value) -> Option<Sizing> {
        match v {
            Value::Ident(i) => match i.as_str() {
                "Auto" => Some(Sizing::Auto),
                "MinContent" => Some(Sizing::MinContent),
                "MaxContent" => Some(Sizing::MaxContent),
                _ => None,
            },
            Value::Tuple(Some(name), items) if items.len() == 1 => {
                let n = items[0].as_f64()? as f32;
                match name.as_str() {
                    "Px" => Some(Sizing::Px(n)),
                    "Percent" => Some(Sizing::Percent(n)),
                    "Fraction" => Some(Sizing::Fr(n)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// One grid track of a `columns` or `rows` prop: `200px`, `1fr`, `auto`, `30%`, or
/// `minmax(100px, 1fr)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    /// The smallest it gets.
    pub min: Sizing,
    /// The most it takes.
    pub max: Sizing,
}

impl Track {
    /// Pixels.
    pub fn px(n: f32) -> Track {
        Track {
            min: Sizing::Px(n),
            max: Sizing::Px(n),
        }
    }

    /// A share of the free space.
    pub fn fr(n: f32) -> Track {
        Track {
            min: Sizing::Auto,
            max: Sizing::Fr(n),
        }
    }

    /// The layout decides.
    pub const AUTO: Track = Track {
        min: Sizing::Auto,
        max: Sizing::Auto,
    };

    /// `minmax(min, max)`.
    pub fn minmax(min: Sizing, max: Sizing) -> Track {
        Track { min, max }
    }

    /// Reads the text of a track (`200px`, `1fr`, `minmax(100, 2fr)`).
    pub fn parse(s: &str) -> Option<Track> {
        let s = s.trim();
        if let Some(inner) = s.strip_prefix("minmax(").and_then(|r| r.strip_suffix(')')) {
            let (a, b) = inner.split_once(',')?;
            let (min, max) = (Sizing::parse(a)?, Sizing::parse(b)?);
            if matches!(min, Sizing::Fr(_)) {
                return None;
            }
            return Some(Track { min, max });
        }
        Some(match Sizing::parse(s)? {
            Sizing::Fr(n) => Track::fr(n),
            one => Track { min: one, max: one },
        })
    }

    /// The text of the track, the shortest way that reads back.
    pub fn text(&self) -> String {
        match (self.min, self.max) {
            (Sizing::Auto, Sizing::Fr(n)) => Sizing::Fr(n).text(),
            (a, b) if a == b => a.text(),
            (a, b) => format!("minmax({}, {})", a.text(), b.text()),
        }
    }

    /// The track as Bevy's reflected `RepeatedGridTrack`, once.
    pub fn ron(&self, times: u16) -> Option<String> {
        Some(format!(
            "(repetition: Count({times}), tracks: [(min_sizing_function: {}, max_sizing_function: {})])",
            self.min.ron(false)?,
            self.max.ron(true)?
        ))
    }

    /// Reads a `RepeatedGridTrack` of a scene: its tracks, as many times as it repeats (an
    /// `AutoFill` is not read).
    pub fn from_value(v: &Value) -> Option<Vec<Track>> {
        let rep = v.at(&["repetition"])?;
        let times = match rep {
            Value::Tuple(Some(n), items) if n == "Count" => items.first()?.as_f64()? as usize,
            _ => return None,
        };
        let Value::List(tracks) = v.at(&["tracks"])? else {
            return None;
        };
        let one: Vec<Track> = tracks
            .iter()
            .map(|t| {
                Some(Track {
                    min: Sizing::from_value(t.at(&["min_sizing_function"])?)?,
                    max: Sizing::from_value(t.at(&["max_sizing_function"])?)?,
                })
            })
            .collect::<Option<_>>()?;
        Some((0..times.min(64)).flat_map(|_| one.clone()).collect())
    }
}

/// A list of tracks as the RON of `grid_template_columns` or `_rows`.
pub fn tracks_ron(tracks: &[Track]) -> Option<String> {
    let parts: Option<Vec<String>> = tracks.iter().map(|t| t.ron(1)).collect();
    Some(format!("[{}]", parts?.join(", ")))
}

/// What a `columns` or `rows` style prop says: a number (that many equal `1fr` tracks) or a list of
/// track texts (`["200px", "1fr", "auto"]`).
pub fn tracks_of_style(v: &Value) -> Option<Vec<Track>> {
    match v {
        Value::Int(_) | Value::Float(_) => {
            let n = v.as_f64()?;
            (1.0..=64.0)
                .contains(&n)
                .then(|| vec![Track::fr(1.0); n as usize])
        }
        Value::List(items) => items
            .iter()
            .map(|i| i.as_str().and_then(Track::parse))
            .collect(),
        Value::Str(s) => s.split_whitespace().map(Track::parse).collect(),
        _ => None,
    }
}

/// A `Val` as RON text: a number is pixels, `"50%"`, `"auto"`, `"12px"`, `"10vw"`, `"10vh"`.
fn val_ron(v: &Value) -> Option<String> {
    match v {
        Value::Int(_) | Value::Float(_) => Some(format!("Px({:?})", v.as_f64()? as f32)),
        Value::Str(s) => {
            let s = s.trim();
            if s == "auto" {
                return Some("Auto".into());
            }
            for (suffix, name) in [
                ("%", "Percent"),
                ("px", "Px"),
                ("vw", "Vw"),
                ("vh", "Vh"),
                ("vmin", "VMin"),
                ("vmax", "VMax"),
            ] {
                if let Some(n) = s.strip_suffix(suffix) {
                    return Some(format!("{name}({:?})", n.trim().parse::<f32>().ok()?));
                }
            }
            s.parse::<f32>().ok().map(|n| format!("Px({n:?})"))
        }
        _ => None,
    }
}

/// A `UiRect` as RON text: one value for all sides, `[vertical, horizontal]` or `[top, right, bottom, left]`.
fn rect_ron(v: &Value) -> Option<String> {
    let (t, r, b, l) = match v {
        Value::List(l) | Value::Tuple(None, l) => match l.as_slice() {
            [a] => (val_ron(a)?, val_ron(a)?, val_ron(a)?, val_ron(a)?),
            [a, b] => (val_ron(a)?, val_ron(b)?, val_ron(a)?, val_ron(b)?),
            [a, b, c, d] => (val_ron(a)?, val_ron(b)?, val_ron(c)?, val_ron(d)?),
            _ => return None,
        },
        one => {
            let s = val_ron(one)?;
            (s.clone(), s.clone(), s.clone(), s)
        }
    };
    Some(format!("(left: {l}, right: {r}, top: {t}, bottom: {b})"))
}

fn word(v: &Value, table: &[(&str, &str)]) -> Option<String> {
    let s = v.as_str().or(match v {
        Value::Ident(i) => Some(i.as_str()),
        _ => None,
    })?;
    table
        .iter()
        .find(|(k, _)| *k == s)
        .map(|(_, r)| (*r).to_string())
}

const ALIGN: &[(&str, &str)] = &[
    ("start", "FlexStart"),
    ("end", "FlexEnd"),
    ("center", "Center"),
    ("stretch", "Stretch"),
    ("baseline", "Baseline"),
];
/// `align_self` and `justify_self` (`auto` follows the parent's `align` / `justify`).
const SELF: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("start", "FlexStart"),
    ("end", "FlexEnd"),
    ("center", "Center"),
    ("stretch", "Stretch"),
    ("baseline", "Baseline"),
];
/// `justify_self`: Bevy's `JustifySelf` has no `FlexStart`.
const JUSTIFY_SELF: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("start", "Start"),
    ("end", "End"),
    ("center", "Center"),
    ("stretch", "Stretch"),
    ("baseline", "Baseline"),
];
const JUSTIFY: &[(&str, &str)] = &[
    ("start", "FlexStart"),
    ("end", "FlexEnd"),
    ("center", "Center"),
    ("stretch", "Stretch"),
    ("between", "SpaceBetween"),
    ("around", "SpaceAround"),
    ("evenly", "SpaceEvenly"),
];

// ---- style sheets -------------------------------------------------------------------------------

/// Why a style sheet could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct StyleError(pub String);

/// The props a class sets (`background`, `padding`, `hover`, ..), in the order of the file.
pub type Props = Vec<(String, Value)>;

/// A `.style.ron`: **tokens** (named colours, sizes, fonts) and **classes** (named sets of props). A prop
/// value that is the string `"$name"` is the token `name`; a class may `extends: ["other"]`.
///
/// ```ron
/// (
///     tokens: { "bg": "#0a0b18", "accent": "#a78bfa", "gap": 8.0 },
///     classes: {
///         "panel":   ( background: "$bg", padding: 12.0, gap: "$gap", radius: 6.0 ),
///         "button":  ( background: "#27283f", padding: [8.0, 16.0], hover: ( background: "$accent" ) ),
///         "title":   ( font_size: 54.0, color: "$accent" ),
///     },
/// )
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleSheet {
    /// Named values.
    pub tokens: BTreeMap<String, Value>,
    /// Named sets of props.
    pub classes: BTreeMap<String, Props>,
}

impl StyleSheet {
    /// Reads the text of a `.style.ron`.
    pub fn read(text: &str) -> Result<StyleSheet, StyleError> {
        let root = Value::parse(text).map_err(|e| StyleError(e.to_string()))?;
        let Value::Struct(_, fields) = &root else {
            return Err(StyleError("a style sheet is a struct".into()));
        };
        let mut out = StyleSheet::default();
        for (k, v) in fields {
            match (k.as_str(), v) {
                ("version", _) => {}
                ("tokens", Value::Map(m)) => {
                    for (k, v) in m {
                        let name = k
                            .as_str()
                            .ok_or_else(|| StyleError("a token's name is a string".into()))?;
                        out.tokens.insert(name.to_string(), v.clone());
                    }
                }
                ("classes", Value::Map(m)) => {
                    for (k, v) in m {
                        let name = k
                            .as_str()
                            .ok_or_else(|| StyleError("a class's name is a string".into()))?;
                        let Value::Struct(_, props) = v else {
                            return Err(StyleError(format!(
                                "class `{name}` is not a struct of props"
                            )));
                        };
                        out.classes.insert(name.to_string(), props.clone());
                    }
                }
                (other, _) => {
                    return Err(StyleError(format!(
                        "a style sheet has `tokens` and `classes`, not `{other}`"
                    )));
                }
            }
        }
        Ok(out)
    }

    /// Writes the sheet as text (for the Studio's token editor, U2).
    pub fn write(&self) -> String {
        let mut s = String::from("(\n    version: 1,\n    tokens: {\n");
        for (k, v) in &self.tokens {
            s.push_str(&format!(
                "        {}: {},\n",
                crate::value::quote(k),
                v.to_ron()
            ));
        }
        s.push_str("    },\n    classes: {\n");
        for (k, props) in &self.classes {
            s.push_str(&format!(
                "        {}: {},\n",
                crate::value::quote(k),
                Value::Struct(None, props.clone()).to_ron()
            ));
        }
        s.push_str("    },\n)\n");
        s
    }

    /// A token's value, following a chain of `"$other"` references.
    pub fn token(&self, name: &str) -> Option<&Value> {
        let mut v = self.tokens.get(name)?;
        for _ in 0..8 {
            match v {
                Value::Str(s) if s.starts_with('$') => v = self.tokens.get(&s[1..])?,
                _ => return Some(v),
            }
        }
        None
    }

    fn resolved(&self, v: &Value) -> Value {
        match v {
            Value::Str(s) if s.starts_with('$') => {
                self.token(&s[1..]).cloned().unwrap_or_else(|| v.clone())
            }
            other => other.clone(),
        }
    }

    /// The props of class `name` with `extends` followed and tokens replaced: later entries win.
    pub fn props(&self, name: &str) -> Props {
        let mut out = Props::new();
        self.collect(name, &mut out, 0);
        out
    }

    fn collect(&self, name: &str, out: &mut Props, depth: usize) {
        let Some(class) = self.classes.get(name) else {
            return;
        };
        if depth > 8 {
            return;
        }
        for (k, v) in class {
            if k == "extends" {
                let parents: Vec<String> = match v {
                    Value::List(l) => l
                        .iter()
                        .filter_map(|p| p.as_str().map(String::from))
                        .collect(),
                    Value::Str(s) => vec![s.clone()],
                    _ => Vec::new(),
                };
                for p in parents {
                    self.collect(&p, out, depth + 1);
                }
            } else {
                let v = match v {
                    Value::Struct(n, fs) => Value::Struct(
                        n.clone(),
                        fs.iter()
                            .map(|(k, v)| (k.clone(), self.resolved(v)))
                            .collect(),
                    ),
                    other => self.resolved(other),
                };
                match out.iter_mut().find(|(ok, _)| ok == k) {
                    Some(slot) => slot.1 = v,
                    None => out.push((k.clone(), v)),
                }
            }
        }
    }

    /// The names of the classes (for the picker).
    pub fn class_names(&self) -> Vec<&str> {
        self.classes.keys().map(String::as_str).collect()
    }
}

/// The props a sheet sets that do nothing: an unknown name or a value that does not read.
/// `(class, prop, why)`.
pub fn check_props(sheet: &StyleSheet) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for name in sheet.classes.keys() {
        for (k, v) in sheet.props(name) {
            if let Err(why) = emit(&k, &v, &mut Vec::new()) {
                out.push((name.clone(), k, why));
            }
        }
    }
    out
}

/// The component fields a style prop sets, `(component, field, RON)` (an empty field is the whole
/// component): what the Studio's editor uses to tell a value that comes from a class from one the
/// widget sets itself (U2).
pub fn prop_parts(key: &str, v: &Value) -> Result<Vec<(String, String, String)>, String> {
    let mut parts = Vec::new();
    emit(key, v, &mut parts)?;
    Ok(parts
        .into_iter()
        .map(|(c, f, r)| (c.to_string(), f, r))
        .collect())
}

/// The style classes a widget names, the implicit class of its kind first (`button`, then
/// `class: "primary big"`): later ones win.
pub fn class_names_of(e: &SceneEntity) -> Vec<String> {
    let mut names = vec![kind_of(e).class().to_string()];
    names.extend(text_field(e, "class").split_whitespace().map(String::from));
    names
}

/// The class that gives the component field `comp.field` its value: the last of `names` whose props
/// (in any of `sheets`, `extends` followed) set it. `None`: no class does.
pub fn class_origin(
    sheets: &[&StyleSheet],
    names: &[String],
    comp: &str,
    field: &str,
) -> Option<String> {
    let mut found = None;
    for n in names {
        for sheet in sheets {
            for (k, v) in sheet.props(n) {
                let Ok(parts) = prop_parts(&k, &v) else {
                    continue;
                };
                if parts.iter().any(|(c, f, _)| c == comp && f == field) {
                    found = Some(n.clone());
                }
            }
        }
    }
    found
}

/// The props a class may set, for completion and the editor's style panel.
pub const PROPS: &[(&str, &str)] = &[
    ("width", "a size: 120, \"50%\", \"auto\", \"10vw\""),
    ("height", "a size"),
    ("min_width", "a size"),
    ("min_height", "a size"),
    ("max_width", "a size"),
    ("max_height", "a size"),
    (
        "padding",
        "a size, [vertical, horizontal] or [top, right, bottom, left]",
    ),
    ("margin", "the same as padding"),
    ("border", "the border's width (the same shapes as padding)"),
    ("gap", "the space between children (a size)"),
    ("direction", "row, column, row_reverse, column_reverse"),
    ("wrap", "true to wrap children"),
    ("grow", "flex grow, a number"),
    ("shrink", "flex shrink, a number"),
    (
        "align",
        "start, center, end, stretch: the children across the direction",
    ),
    (
        "justify",
        "start, center, end, between, around, evenly: the children along the direction",
    ),
    ("align_self", "auto, start, center, end, stretch"),
    ("position", "relative or absolute"),
    ("left", "a size (absolute position)"),
    ("right", "a size"),
    ("top", "a size"),
    ("bottom", "a size"),
    ("display", "flex, grid or none"),
    (
        "columns",
        "grid: the number of equal columns, or a list of tracks [\"200px\", \"1fr\", \"auto\", \"minmax(100px, 1fr)\"]",
    ),
    ("rows", "grid: the same as columns, for the rows"),
    ("justify_self", "auto, start, center, end, stretch"),
    ("overflow", "visible, clip, scroll"),
    ("radius", "corner radius in pixels"),
    (
        "background",
        "a colour: \"#rrggbb[aa]\", \"$token\", [r, g, b, a]",
    ),
    ("color", "text colour"),
    ("border_color", "a colour"),
    ("font_size", "pixels"),
    ("font", "a font asset path, or a fallback list [\"pixel.ttf\", \"fallback.ttf\"]"),
    (
        "readable_on_shift",
        "true (default) or false: the text shows in the readable font while Shift is held over it, or always when the player asked",
    ),
    (
        "diegetic",
        "true for the world's own writing (a book, a note, a seal): the readable font never replaces it",
    ),
    ("text_align", "left, center, right"),
    ("z", "a global z index"),
    (
        "hover",
        "( background: .., color: .. ) while the pointer is over the widget",
    ),
    (
        "pressed",
        "( background: .., color: .. ) while it is pressed",
    ),
    (
        "disabled",
        "( background: .., color: .. ) while it is disabled",
    ),
];

/// One field of a component a prop sets: `(component, field, RON)`; an empty field is the whole component.
type Part = (&'static str, String, String);

/// Turns one prop into component values.
fn emit(key: &str, v: &Value, out: &mut Vec<Part>) -> Result<(), String> {
    let bad = |what: &str| format!("`{key}` wants {what}, not {}", v.to_ron());
    match key {
        "width" | "height" | "min_width" | "min_height" | "max_width" | "max_height" | "left"
        | "right" | "top" | "bottom" => {
            let r = val_ron(v).ok_or_else(|| bad("a size (12, \"50%\", \"auto\")"))?;
            out.push(("Node", key.to_string(), r));
        }
        "padding" | "margin" | "border" => {
            let r = rect_ron(v).ok_or_else(|| bad("a size, [v, h] or [t, r, b, l]"))?;
            out.push(("Node", key.to_string(), r));
        }
        "gap" => {
            let r = val_ron(v).ok_or_else(|| bad("a size"))?;
            out.push(("Node", "row_gap".into(), r.clone()));
            out.push(("Node", "column_gap".into(), r));
        }
        "direction" => {
            let r = word(
                v,
                &[
                    ("row", "Row"),
                    ("column", "Column"),
                    ("row_reverse", "RowReverse"),
                    ("column_reverse", "ColumnReverse"),
                ],
            )
            .ok_or_else(|| bad("row, column, row_reverse or column_reverse"))?;
            out.push(("Node", "flex_direction".into(), r));
        }
        "wrap" => {
            let b = v.as_bool().ok_or_else(|| bad("true or false"))?;
            out.push((
                "Node",
                "flex_wrap".into(),
                if b { "Wrap" } else { "NoWrap" }.into(),
            ));
        }
        "grow" | "shrink" => {
            let n = v.as_f64().ok_or_else(|| bad("a number"))?;
            out.push(("Node", format!("flex_{key}"), format!("{:?}", n as f32)));
        }
        "align" => {
            let r = word(v, ALIGN).ok_or_else(|| bad("start, center, end or stretch"))?;
            out.push(("Node", "align_items".into(), r));
        }
        "align_self" | "justify_self" => {
            let table = if key == "align_self" {
                SELF
            } else {
                JUSTIFY_SELF
            };
            let r = word(v, table).ok_or_else(|| bad("auto, start, center, end or stretch"))?;
            out.push(("Node", key.to_string(), r));
        }
        "justify" => {
            let r = word(v, JUSTIFY)
                .ok_or_else(|| bad("start, center, end, between, around or evenly"))?;
            out.push(("Node", "justify_content".into(), r));
        }
        "position" => {
            let r = word(v, &[("relative", "Relative"), ("absolute", "Absolute")])
                .ok_or_else(|| bad("relative or absolute"))?;
            out.push(("Node", "position_type".into(), r));
        }
        "display" => {
            let r = word(v, &[("flex", "Flex"), ("grid", "Grid"), ("none", "None")])
                .ok_or_else(|| bad("flex, grid or none"))?;
            out.push(("Node", "display".into(), r));
        }
        "columns" | "rows" => {
            let tracks = tracks_of_style(v)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| {
                    bad("a number of equal tracks, or a list like [\"200px\", \"1fr\", \"auto\"]")
                })?;
            let r = tracks_ron(&tracks)
                .ok_or_else(|| bad("tracks (a `fr` is a maximum: minmax(100px, 1fr))"))?;
            out.push(("Node", "display".into(), "Grid".into()));
            out.push((
                "Node",
                if key == "columns" {
                    "grid_template_columns"
                } else {
                    "grid_template_rows"
                }
                .into(),
                r,
            ));
        }
        "overflow" => {
            let r = word(
                v,
                &[
                    ("visible", "(x: Visible, y: Visible)"),
                    ("clip", "(x: Clip, y: Clip)"),
                    ("scroll", "(x: Visible, y: Scroll)"),
                    ("scroll_x", "(x: Scroll, y: Visible)"),
                ],
            )
            .ok_or_else(|| bad("visible, clip, scroll or scroll_x"))?;
            out.push(("Node", "overflow".into(), r));
        }
        "radius" => {
            let n = val_ron(v).ok_or_else(|| bad("a size"))?;
            let c = format!("(x: {n}, y: {n})");
            let r = format!("(top_left: {c}, top_right: {c}, bottom_right: {c}, bottom_left: {c})");
            out.push(("Node", "border_radius".into(), r));
        }
        "background" => {
            let c = color_of(v).ok_or_else(|| bad("a colour (\"#rrggbb\")"))?;
            out.push((
                "BackgroundColor",
                String::new(),
                format!("({})", color_ron(c)),
            ));
        }
        "color" => {
            let c = color_of(v).ok_or_else(|| bad("a colour (\"#rrggbb\")"))?;
            out.push(("TextColor", String::new(), format!("({})", color_ron(c))));
        }
        "border_color" => {
            let c = color_of(v).ok_or_else(|| bad("a colour (\"#rrggbb\")"))?;
            let c = color_ron(c);
            out.push((
                "BorderColor",
                String::new(),
                format!("(top: {c}, right: {c}, bottom: {c}, left: {c})"),
            ));
        }
        "font_size" => {
            let n = v.as_f64().ok_or_else(|| bad("a number of pixels"))?;
            out.push((
                "TextFont",
                "font_size".into(),
                format!("Px({:?})", n as f32),
            ));
        }
        "font" => {
            // Bevy 0.20: `TextFont.font` is a `FontSource`; a file is its `Handle` variant, and a
            // list `["pixel.ttf", "fallback.ttf"]` is `List([..])`: a glyph the first font lacks
            // (`ã`, `ç`, `·` in a pixel font) is drawn from the next one that has it
            let ron = match v {
                Value::Str(p) => format!("Handle({})", crate::value::quote(p)),
                Value::List(xs) if !xs.is_empty() => {
                    let items: Option<Vec<String>> = xs
                        .iter()
                        .map(|x| x.as_str().map(|p| format!("Handle({})", crate::value::quote(p))))
                        .collect();
                    let items = items.ok_or_else(|| bad("a font path or a list of font paths"))?;
                    format!("List([{}])", items.join(", "))
                }
                _ => return Err(bad("a font path or a list of font paths")),
            };
            out.push(("TextFont", "font".into(), ron));
        }
        "readable_on_shift" | "diegetic" => {
            let b = v.as_bool().ok_or_else(|| bad("true or false"))?;
            out.push(("UiWidget", key.to_string(), b.to_string()));
        }
        "text_align" => {
            let r = word(
                v,
                &[("left", "Left"), ("center", "Center"), ("right", "Right")],
            )
            .ok_or_else(|| bad("left, center or right"))?;
            out.push(("TextLayout", "justify".into(), r));
        }
        "z" => {
            let n = v.as_f64().ok_or_else(|| bad("a number"))? as i32;
            out.push(("GlobalZIndex", String::new(), format!("({n})")));
        }
        "hover" | "pressed" | "disabled" => {
            let Value::Struct(_, fs) = v else {
                return Err(bad("( background: .., color: .., border_color: .. )"));
            };
            for (k, x) in fs {
                let part = match k.as_str() {
                    "background" => "bg",
                    "color" => "text",
                    "border_color" => "border",
                    _ => {
                        return Err(format!(
                            "`{key}` sets `background`, `color` and `border_color`, not `{k}`"
                        ));
                    }
                };
                let c = color_of(x).ok_or_else(|| format!("`{key}.{k}` wants a colour"))?;
                out.push((
                    "UiStates",
                    format!("{key}_{part}"),
                    format!("Some({})", color_ron(c)),
                ));
            }
        }
        other => {
            let known: Vec<&str> = PROPS.iter().map(|(k, _)| *k).collect();
            return Err(format!(
                "`{other}` is not a style prop; the props are {}",
                known.join(", ")
            ));
        }
    }
    Ok(())
}

/// Sets `field` of the component `ty` to the parsed RON `ron`, unless the entity already sets it. An
/// empty `field` is the whole component (a newtype), which an entity that has it keeps.
fn merge(entity: &mut SceneEntity, ty: &str, field: &str, ron: &str) {
    let Ok(new) = Value::parse(ron) else { return };
    match entity.components.iter_mut().find(|c| c.ty == ty) {
        None => {
            let value = if field.is_empty() {
                new
            } else {
                Value::Struct(None, vec![(field.to_string(), new)])
            };
            entity.components.push(ComponentData {
                ty: ty.into(),
                value,
            });
        }
        Some(c) => {
            if field.is_empty() {
                return; // the file's own value wins
            }
            match &mut c.value {
                Value::Struct(_, fs) if !fs.iter().any(|(k, _)| k == field) => {
                    fs.push((field.to_string(), new));
                }
                v @ Value::Unit => *v = Value::Struct(None, vec![(field.to_string(), new)]),
                _ => {}
            }
        }
    }
}

/// Applies the classes of every widget of the flat `scene` as components: the widget's own values win
/// over a class, a later class wins over an earlier one, and every widget has the implicit class of its
/// kind first (`button`). Returns what could not be applied.
pub fn apply_styles(scene: &mut Scene, sheets: &[&StyleSheet]) -> Vec<String> {
    let mut problems = Vec::new();
    // the label a built Button or Toggle carries is drawn with the font and the colour of its widget
    let mut letters: Vec<(String, Vec<ComponentData>)> = Vec::new();
    for e in &mut scene.entities {
        if e.component(UI_WIDGET).is_none() && e.component("Text").is_none() {
            continue;
        }
        if let Some(owner) = e.id.strip_suffix(LABEL)
            && e.component(UI_WIDGET).is_none()
            && let Some((_, parts)) = letters.iter().find(|(id, _)| id == owner)
        {
            for c in parts {
                if e.component(&c.ty).is_none() {
                    e.components.push(c.clone());
                }
            }
        }
        let kind = kind_of(e);
        let class = text_field(e, "class");
        let mut names: Vec<String> = vec![kind.class().to_string()];
        names.extend(class.split_whitespace().map(String::from));
        let mut props = Props::new();
        for n in &names {
            for sheet in sheets {
                for (k, v) in sheet.props(n) {
                    match props.iter_mut().find(|(ok, _)| *ok == k) {
                        Some(slot) => slot.1 = v,
                        None => props.push((k, v)),
                    }
                }
            }
        }
        let mut parts = Vec::new();
        for (k, v) in &props {
            if let Err(why) = emit(k, v, &mut parts) {
                problems.push(format!("`{}`: {why}", e.id));
            }
        }
        for (ty, field, ron) in parts {
            merge(e, ty, &field, &ron);
        }
        if matches!(kind, WidgetKind::Button | WidgetKind::Toggle) {
            let of = ["TextFont", "TextColor"]
                .iter()
                .filter_map(|ty| e.component(ty).cloned())
                .collect();
            letters.push((e.id.clone(), of));
        }
    }
    problems
}

/// What the id of a built widget's label ends with.
const LABEL: &str = ".label";

// ---- the builder --------------------------------------------------------------------------------

/// A handle to a widget the [`Builder`] made.
pub type Handle = usize;

#[derive(Clone, Debug)]
struct Built {
    kind: WidgetKind,
    content: String,
    props: Props,
    children: Vec<Handle>,
}

/// Parses `"gap: 8; padding: 12; class: panel; id: hud"`: the props string every builder function takes.
/// Values are numbers, `true`/`false`, `[a, b]` lists, or text (`#hex`, `50%`, `center`, `$token`).
pub fn parse_props(text: &str) -> Result<Props, String> {
    let mut out = Props::new();
    for part in text.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (k, v) = part
            .split_once(':')
            .ok_or_else(|| format!("`{part}` is not `name: value`"))?;
        let (k, v) = (k.trim(), v.trim());
        let value = if let Ok(i) = v.parse::<i64>() {
            Value::Int(i)
        } else if let Ok(f) = v.parse::<f64>() {
            Value::Float(f)
        } else if v == "true" || v == "false" {
            Value::Bool(v == "true")
        } else if v.starts_with('[') && v.ends_with(']') {
            let items: Vec<Value> = v[1..v.len() - 1]
                .split(',')
                .map(|x| {
                    let x = x.trim();
                    x.parse::<f64>()
                        .map(Value::Float)
                        .unwrap_or_else(|_| Value::str(x))
                })
                .collect();
            Value::List(items)
        } else {
            Value::str(v)
        };
        out.push((k.to_string(), value));
    }
    Ok(out)
}

/// Builds a widget tree in memory and turns it into the [`Scene`] a `.ui.ron` of the same tree would
/// read as. `ui::spawn(path)` and `ui::spawn_node(widget)` of the Gobo `ui` module spawn the two the
/// same way.
///
/// The keys of the props string besides the style props (see [`PROPS`]): `id` (the entity's id; default
/// `w1`, `w2`..), `name`, `class`, `on_click`, `on_change`, and per kind `value`, `min`, `max`, `step`,
/// `on`, `placeholder`.
#[derive(Clone, Debug, Default)]
pub struct Builder {
    nodes: Vec<Built>,
}

const SPECIAL: &[&str] = &[
    "id",
    "class",
    "on_click",
    "on_change",
    "diegetic",
    "readable_on_shift",
    "name",
    "value",
    "min",
    "max",
    "step",
    "on",
    "placeholder",
];

impl Builder {
    /// An empty builder.
    pub fn new() -> Builder {
        Builder::default()
    }

    /// How many widgets it holds.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// No widgets.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// A widget with its content (the text of a `Text`, the label of a `Button`, the path of an `Image`,
    /// the items of a `List` joined by `\n`), its props string and its children.
    pub fn add(
        &mut self,
        kind: WidgetKind,
        content: &str,
        props: &str,
        children: &[Handle],
    ) -> Result<Handle, String> {
        let props = parse_props(props)?;
        for c in children {
            if *c >= self.nodes.len() {
                return Err(format!("widget {c} does not exist"));
            }
        }
        self.nodes.push(Built {
            kind,
            content: content.to_string(),
            props,
            children: children.to_vec(),
        });
        Ok(self.nodes.len() - 1)
    }

    /// The scene of the tree under `root`. Ids are the props' `id`, else `w<n>` by the order of the walk.
    pub fn scene(&self, root: Handle, name: &str) -> Scene {
        let mut scene = Scene {
            version: crate::format::VERSION,
            role: Role::Level,
            name: name.to_string(),
            ..Scene::default()
        };
        let mut n = 0usize;
        self.emit(root, None, &mut scene, &mut n);
        scene
    }

    fn emit(&self, h: Handle, parent: Option<&str>, scene: &mut Scene, n: &mut usize) {
        let b = &self.nodes[h];
        *n += 1;
        let prop = |k: &str| b.props.iter().find(|(pk, _)| pk == k).map(|(_, v)| v);
        let id = prop("id")
            .and_then(Value::as_str)
            .map_or_else(|| format!("w{n}"), String::from);
        let mut e = SceneEntity {
            id: id.clone(),
            name: prop("name")
                .and_then(Value::as_str)
                .map_or_else(|| id.clone(), String::from),
            parent: parent.map(String::from),
            locked: false,
            components: Vec::new(),
            instance: None,
        };
        let str_prop = |k: &str| {
            prop(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let mut w = vec![("kind".to_string(), Value::Ident(b.kind.name().into()))];
        for k in ["class", "on_click", "on_change"] {
            let s = str_prop(k);
            if !s.is_empty() {
                w.push((k.to_string(), Value::Str(s)));
            }
        }
        for k in ["diegetic", "readable_on_shift"] {
            if let Some(on) = prop(k).and_then(Value::as_bool) {
                w.push((k.to_string(), Value::Bool(on)));
            }
        }
        e.components.push(ComponentData {
            ty: UI_WIDGET.into(),
            value: Value::Struct(None, w),
        });
        // style props become the Node and colours the entity carries itself (they win over a class)
        let mut parts: Vec<Part> = Vec::new();
        for (k, v) in &b.props {
            if !SPECIAL.contains(&k.as_str()) {
                let _ = emit(k, v, &mut parts);
            }
        }
        let num = |k: &str, d: f64| prop(k).and_then(Value::as_f64).unwrap_or(d);
        let comp = |ty: &str, fields: Vec<(&str, Value)>| ComponentData {
            ty: ty.into(),
            value: Value::Struct(
                None,
                fields
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
            ),
        };
        let mut label: Option<String> = None;
        match b.kind {
            WidgetKind::Text => e.components.push(ComponentData {
                ty: "Text".into(),
                value: Value::Tuple(None, vec![Value::Str(b.content.clone())]),
            }),
            WidgetKind::Button => label = Some(b.content.clone()),
            WidgetKind::Toggle => {
                e.components.push(comp(
                    "UiToggle",
                    vec![(
                        "on",
                        Value::Bool(prop("on").and_then(Value::as_bool).unwrap_or(false)),
                    )],
                ));
                if !b.content.is_empty() {
                    label = Some(b.content.clone());
                }
            }
            WidgetKind::Image => e.components.push(comp(
                "ImageNode",
                vec![("image", Value::Str(b.content.clone()))],
            )),
            WidgetKind::Slider => e.components.push(comp(
                "UiSlider",
                vec![
                    ("min", Value::Float(num("min", 0.0))),
                    ("max", Value::Float(num("max", 1.0))),
                    ("value", Value::Float(num("value", 0.0))),
                    ("step", Value::Float(num("step", 0.0))),
                ],
            )),
            WidgetKind::Progress => e.components.push(comp(
                "UiProgress",
                vec![("value", Value::Float(num("value", 0.0)))],
            )),
            WidgetKind::List => e.components.push(comp(
                "UiList",
                vec![(
                    "items",
                    Value::List(
                        b.content
                            .split('\n')
                            .filter(|s| !s.is_empty())
                            .map(Value::str)
                            .collect(),
                    ),
                )],
            )),
            WidgetKind::TextInput => e.components.push(comp(
                "UiTextInput",
                vec![
                    ("text", Value::Str(b.content.clone())),
                    ("placeholder", Value::Str(str_prop("placeholder"))),
                ],
            )),
            WidgetKind::Panel | WidgetKind::Scroll => {}
        }
        if matches!(b.kind, WidgetKind::Scroll) {
            parts.push(("Node", "overflow".into(), "(x: Visible, y: Scroll)".into()));
        }
        for (ty, field, ron) in parts {
            merge(&mut e, ty, &field, &ron);
        }
        if e.component("Node").is_none() {
            e.components.push(ComponentData {
                ty: "Node".into(),
                value: Value::Unit,
            });
        }
        scene.entities.push(e);
        if let Some(text) = label {
            scene.entities.push(SceneEntity {
                id: format!("{id}{LABEL}"),
                name: "label".into(),
                parent: Some(id.clone()),
                locked: false,
                components: vec![
                    ComponentData {
                        ty: "Node".into(),
                        value: Value::Unit,
                    },
                    ComponentData {
                        ty: "Text".into(),
                        value: Value::Tuple(None, vec![Value::Str(text)]),
                    },
                ],
                instance: None,
            });
        }
        for c in &b.children {
            self.emit(*c, Some(&id), scene, n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_button_writes_its_label_in_its_own_style() {
        let sheet = StyleSheet::read(
            "( version: 1, classes: { \"text\": ( color: \"#111111\", font_size: 10.0 ), \"big\": ( color: \"#ffffff\", font_size: 40.0 ) } )",
        )
        .unwrap();
        let mut b = Builder::new();
        let h = b.add(WidgetKind::Button, "Go", "id: go; class: big", &[]).unwrap();
        let mut scene = b.scene(h, "t");
        assert!(apply_styles(&mut scene, &[&sheet]).is_empty());
        let of = |id: &str| scene.entities.iter().find(|e| e.id == id).unwrap();
        for ty in ["TextFont", "TextColor"] {
            assert_eq!(of("go").component(ty).unwrap().value, of("go.label").component(ty).unwrap().value);
        }
    }

    #[test]
    fn a_style_font_list_is_a_fallback_chain() {
        let v = Value::List(vec![Value::Str("fonts/m6x11.ttf".into()), Value::Str("fonts/noto.ttf".into())]);
        let parts = prop_parts("font", &v).unwrap();
        assert_eq!(parts[0].2, "List([Handle(\"fonts/m6x11.ttf\"), Handle(\"fonts/noto.ttf\")])");
        assert!(prop_parts("font", &Value::List(vec![Value::Int(3)])).is_err());
        assert!(prop_parts("font", &Value::List(vec![])).is_err());
    }

    #[test]
    fn a_style_hover_sets_the_border_colour() {
        let v = Value::parse("(border_color: \"#00ff00\", background: \"#000000\")").unwrap();
        let parts = prop_parts("hover", &v).unwrap();
        assert!(parts.iter().any(|p| p.0 == "UiStates" && p.1 == "hover_border"), "{parts:?}");
        let bad = Value::parse("(padding: 3.0)").unwrap();
        assert!(prop_parts("hover", &bad).is_err());
    }

    #[test]
    fn a_style_font_is_a_font_source_handle() {
        // Bevy 0.20: TextFont.font is a FontSource, so a path must be its Handle variant
        let parts = prop_parts("font", &Value::Str("fonts/m6x11.ttf".into())).unwrap();
        assert_eq!(parts, vec![("TextFont".to_string(), "font".to_string(), "Handle(\"fonts/m6x11.ttf\")".to_string())]);
    }

    #[test]
    fn templates_show_values_with_specs() {
        let t =
            Template::parse("SCORE {score:000000}  BEST {best:0}  {hp:0.0}%  {name:>6}").unwrap();
        assert_eq!(
            t.vars().collect::<Vec<_>>(),
            ["score", "best", "hp", "name"]
        );
        let s = t.render(|v| match v {
            "score" => Some(Shown::Int(1200)),
            "best" => Some(Shown::Int(7)),
            "hp" => Some(Shown::Float(55.0)),
            "name" => Some(Shown::Str("ana".into())),
            _ => None,
        });
        assert_eq!(s, "SCORE 001200  BEST 7  55.0%     ana");
        assert!(Template::parse("no variables here").is_none());
        assert!(Template::parse("{ 1 } and \\{x}").is_none());
        let t = Template::parse("a {x} b").unwrap();
        assert_eq!(t.render(|_| None), "a ?x b");
    }

    #[test]
    fn classes_extend_and_resolve_tokens() {
        let sheet = StyleSheet::read(
            r##"(tokens: {"bg": "#102030", "pad": 8.0, "alias": "$bg"},
                classes: {
                    "panel": (background: "$alias", padding: "$pad"),
                    "big": (extends: ["panel"], padding: 20.0, hover: (background: "#ffffff")),
                })"##,
        )
        .unwrap();
        let p = sheet.props("big");
        let get = |k: &str| p.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.clone());
        assert_eq!(get("padding"), Some(Value::Float(20.0)));
        assert_eq!(get("background"), Some(Value::str("#102030")));
        assert!(check_props(&sheet).is_empty());
        let again = StyleSheet::read(&sheet.write()).unwrap();
        assert_eq!(again, sheet);
        let bad = StyleSheet::read(r#"(classes: {"x": (colour: "red")})"#).unwrap();
        assert_eq!(check_props(&bad).len(), 1);
    }

    #[test]
    fn the_builder_and_the_styles_make_a_scene() {
        let mut b = Builder::new();
        let t = b
            .add(
                WidgetKind::Text,
                "Score: {score}",
                "id: score; font_size: 30",
                &[],
            )
            .unwrap();
        let play = b
            .add(
                WidgetKind::Button,
                "Play",
                "id: play; on_click: start; class: primary",
                &[],
            )
            .unwrap();
        let col = b
            .add(
                WidgetKind::Panel,
                "",
                "id: menu; gap: 8; padding: [4, 8]; direction: column",
                &[t, play],
            )
            .unwrap();
        let mut scene = b.scene(col, "menu");
        assert_eq!(
            scene
                .entities
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            ["menu", "score", "play", "play.label"]
        );
        assert_eq!(scene.entities[2].parent.as_deref(), Some("menu"));
        let sheet = StyleSheet::read(
            r##"(classes: {"button": (background: "#222222", color: "#ffffff"), "primary": (background: "#a78bfa")})"##,
        )
        .unwrap();
        let probs = apply_styles(&mut scene, &[&sheet]);
        assert!(probs.is_empty(), "{probs:?}");
        let play = &scene.entities[2];
        // the later class wins over the implicit one
        assert!(
            play.component("BackgroundColor")
                .unwrap()
                .value
                .to_ron()
                .contains("0.654"),
            "{:?}",
            play.component("BackgroundColor")
        );
        assert_eq!(widgets(&scene)[2].on_click, "start");
        assert_eq!(widgets(&scene)[2].kind, WidgetKind::Button);
    }

    #[test]
    fn a_widget_can_opt_out_of_the_readable_font() {
        let mut b = Builder::new();
        let plain = b.add(WidgetKind::Text, "menu", "id: plain", &[]).unwrap();
        let sign = b
            .add(WidgetKind::Text, "sign", "id: sign; diegetic: true", &[])
            .unwrap();
        let note = b
            .add(
                WidgetKind::Text,
                "note",
                "id: note; readable_on_shift: false",
                &[],
            )
            .unwrap();
        let col = b
            .add(WidgetKind::Panel, "", "id: root", &[plain, sign, note])
            .unwrap();
        let scene = b.scene(col, "root");
        let ron = |id: &str| {
            scene
                .entities
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.component("UiWidget"))
                .map(|c| c.value.to_ron())
                .unwrap()
        };
        assert!(!ron("plain").contains("diegetic") && !ron("plain").contains("readable_on_shift"));
        assert!(ron("sign").contains("diegetic: true"), "{}", ron("sign"));
        assert!(ron("note").contains("readable_on_shift: false"), "{}", ron("note"));
    }

    #[test]
    fn the_controller_is_on_the_root() {
        let s = crate::format::read(
            r#"(version: 1, role: Level, name: "hud", entities: [
                (id: "root", name: "root", components: {"Node": (), "hud::Hud": ()}),
                (id: "score", name: "score", parent: "root", components: {"Text": ("0"), "PointLight": ()}),
            ])"#,
        )
        .unwrap();
        assert_eq!(controller(&s).map(|c| c.0), Some("hud::Hud"));
        assert_eq!(
            problems(&s),
            ["`score` has `PointLight`, which is not a UI component"]
        );
    }
}
