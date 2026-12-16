//! The action map (`.input.ron`) as a model, and line-surgical edits of its text (U3).
//!
//! The file is Gobo's (`bevy_gobo::input`): `(actions: [(name: "fire", kind: Button, bindings:
//! [Key("Space"), Pad("South")]), ..])`. [`InputMap::read`] reads it; every edit is a function from
//! text to text that splices only the value it changes, so comments, the layout and the other
//! actions stay as they were and an unchanged file is byte for byte the same.
//!
//! No Bevy here: the key tables, the conflict search and the script rename are plain Rust.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::Deserialize;

/// A new, empty action map.
pub const TEMPLATE: &str = "// The actions of the game and what drives each one. A script reads them as\n// `input::pressed(Action::Fire)`: each name becomes a variant of `Action`.\n// kind: Button (pressed or not), Axis (-1 to 1) or Vec2 (length at most 1).\n(\n    actions: [\n    ],\n)\n";

/// Is this document an input map?
pub fn is_input(doc: &crate::document::Document) -> bool {
    doc.kind() == Some(&crate::kind::kinds::INPUT_MAP)
}

/// What an action's value is.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Button,
    Axis,
    Vec2,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Button, Kind::Axis, Kind::Vec2];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Button => "Button",
            Kind::Axis => "Axis",
            Kind::Vec2 => "Vec2",
        }
    }
}

/// What drives an action (the variants of `bevy_gobo::input::Binding`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub enum Binding {
    Key(String),
    Mouse(String),
    Pad(String),
    PadAxis(String),
    Stick(String),
    /// The mouse wheel, `"Y"` or `"X"`: notches turned this frame.
    Wheel(String),
    KeyAxis {
        neg: Vec<String>,
        pos: Vec<String>,
    },
    Keys {
        up: Vec<String>,
        down: Vec<String>,
        left: Vec<String>,
        right: Vec<String>,
    },
    /// A key with modifiers held (`Chord(mods: ["Shift"], key: "W")`).
    Chord {
        mods: Vec<String>,
        key: String,
    },
}

/// The modifiers a chord can name, in the order they are written.
pub const MODIFIERS: &[&str] = &["Shift", "Ctrl", "Alt", "Cmd"];

/// Which of [`MODIFIERS`] a name is (the game also takes `Control`, `Option`, `Super`, `Meta`).
pub fn modifier_id(name: &str) -> Option<usize> {
    match name {
        "Shift" => Some(0),
        "Ctrl" | "Control" => Some(1),
        "Alt" | "Option" => Some(2),
        "Cmd" | "Super" | "Meta" => Some(3),
        _ => None,
    }
}

/// Which modifier a key is (`ShiftLeft` is 0), if it is one.
pub fn modifier_of_key(key: &str) -> Option<usize> {
    match key_id(key).as_str() {
        "ShiftLeft" | "ShiftRight" => Some(0),
        "ControlLeft" | "ControlRight" => Some(1),
        "AltLeft" | "AltRight" => Some(2),
        "SuperLeft" | "SuperRight" => Some(3),
        _ => None,
    }
}

/// One action of the map.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    pub kind: Kind,
    #[serde(default)]
    pub bindings: Vec<Binding>,
    /// Sticks and axes under this are zero (default: the game's 0.15).
    #[serde(default)]
    pub deadzone: Option<f32>,
    /// Negates an axis (the y of a vec2).
    #[serde(default)]
    pub invert: bool,
    /// The group the action belongs to (`"menu"`, `"game"`); empty is the default group. Two
    /// actions on one input are a conflict only inside the same context.
    #[serde(default)]
    pub context: String,
}

#[derive(Deserialize)]
struct File {
    actions: Vec<Action>,
}

/// A map read from a file.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct InputMap {
    pub actions: Vec<Action>,
}

impl InputMap {
    /// Reads the text and checks it the way the game does (names of keys, two actions of one name).
    pub fn read(text: &str) -> Result<InputMap, String> {
        let f: File = ron::from_str(text).map_err(|e| e.to_string())?;
        let mut seen = std::collections::HashSet::new();
        for a in &f.actions {
            if !seen.insert(variant_name(&a.name)) {
                return Err(format!(
                    "two actions are called `{}`",
                    variant_name(&a.name)
                ));
            }
            for b in &a.bindings {
                check_binding(b).map_err(|e| format!("action `{}`: {e}", a.name))?;
            }
        }
        // the spans must be findable too (the edits need them)
        spans(text)?;
        Ok(InputMap { actions: f.actions })
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.actions.iter().position(|a| a.name == name)
    }
}

/// `fire_missile` -> `FireMissile`: the variant of the generated `Action` enum.
pub fn variant_name(action: &str) -> String {
    action
        .split(['_', '-', ' '])
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}

// ---- names of inputs --------------------------------------------------------------------------

/// Bevy's `KeyCode` variants the game's map understands.
pub const KEYS: &[&str] = &[
    "KeyA",
    "KeyB",
    "KeyC",
    "KeyD",
    "KeyE",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyI",
    "KeyJ",
    "KeyK",
    "KeyL",
    "KeyM",
    "KeyN",
    "KeyO",
    "KeyP",
    "KeyQ",
    "KeyR",
    "KeyS",
    "KeyT",
    "KeyU",
    "KeyV",
    "KeyW",
    "KeyX",
    "KeyY",
    "KeyZ",
    "Digit0",
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Space",
    "Enter",
    "Escape",
    "Tab",
    "Backspace",
    "ShiftLeft",
    "ShiftRight",
    "ControlLeft",
    "ControlRight",
    "AltLeft",
    "AltRight",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Insert",
    "Delete",
    "Comma",
    "Period",
    "Slash",
    "Semicolon",
    "Quote",
    "Minus",
    "Equal",
    "Backquote",
    "BracketLeft",
    "BracketRight",
    "Backslash",
    "Numpad0",
    "Numpad1",
    "Numpad2",
    "Numpad3",
    "Numpad4",
    "Numpad5",
    "Numpad6",
    "Numpad7",
    "Numpad8",
    "Numpad9",
];
pub const MOUSE: &[&str] = &["Left", "Right", "Middle", "Back", "Forward"];
pub const PAD_BUTTONS: &[&str] = &[
    "South",
    "East",
    "North",
    "West",
    "LeftTrigger",
    "LeftTrigger2",
    "RightTrigger",
    "RightTrigger2",
    "Select",
    "Start",
    "Mode",
    "LeftThumb",
    "RightThumb",
    "DPadUp",
    "DPadDown",
    "DPadLeft",
    "DPadRight",
];
pub const PAD_AXES: &[&str] = &[
    "LeftStickX",
    "LeftStickY",
    "RightStickX",
    "RightStickY",
    "LeftZ",
    "RightZ",
];
pub const STICKS: &[&str] = &["Left", "Right"];
pub const WHEELS: &[&str] = &["Y", "X"];

/// The full name of a key: `W` and `KeyW` are one key, `1` and `Digit1` too.
pub fn key_id(name: &str) -> String {
    let mut cs = name.chars();
    if let (Some(c), None) = (cs.next(), cs.next()) {
        if c.is_ascii_alphabetic() {
            return format!("Key{}", c.to_ascii_uppercase());
        }
        if c.is_ascii_digit() {
            return format!("Digit{c}");
        }
    }
    name.to_string()
}

/// How a key is written in the file: a letter or digit bare (`W`), any other by name.
pub fn key_spelling(name: &str) -> String {
    let id = key_id(name);
    if let Some(l) = id.strip_prefix("Key").filter(|l| l.len() == 1) {
        return l.to_string();
    }
    if let Some(d) = id.strip_prefix("Digit").filter(|d| d.len() == 1) {
        return d.to_string();
    }
    id
}

/// What a key is called on screen (`W`, `Space`, `Arrow Left`).
pub fn key_label(name: &str) -> String {
    let id = key_id(name);
    if let Some(l) = id.strip_prefix("Key").filter(|l| l.len() == 1) {
        return l.to_string();
    }
    if let Some(d) = id.strip_prefix("Digit").filter(|d| d.len() == 1) {
        return d.to_string();
    }
    spaced(&id)
}

fn spaced(id: &str) -> String {
    let mut s = String::new();
    for (i, c) in id.chars().enumerate() {
        if i > 0 && c.is_ascii_uppercase() {
            s.push(' ');
        }
        s.push(c);
    }
    s
}

pub fn is_key(name: &str) -> bool {
    KEYS.contains(&key_id(name).as_str())
}

/// Does every name in the binding mean something to the game?
pub fn check_binding(b: &Binding) -> Result<(), String> {
    let key = |n: &String| {
        is_key(n)
            .then_some(())
            .ok_or_else(|| format!("`{n}` is not a key"))
    };
    let from = |set: &[&str], n: &String, what: &str| {
        set.contains(&n.as_str())
            .then_some(())
            .ok_or_else(|| format!("`{n}` is not {what}"))
    };
    match b {
        Binding::Key(n) => key(n),
        Binding::Mouse(n) => from(MOUSE, n, "a mouse button"),
        Binding::Pad(n) => from(PAD_BUTTONS, n, "a gamepad button"),
        Binding::PadAxis(n) => from(PAD_AXES, n, "a gamepad axis"),
        Binding::Stick(n) => from(STICKS, n, "a stick (Left or Right)"),
        Binding::Wheel(n) => from(WHEELS, n, "a direction of the wheel (X or Y)"),
        Binding::KeyAxis { neg, pos } => neg.iter().chain(pos).try_for_each(key),
        Binding::Keys {
            up,
            down,
            left,
            right,
        } => up
            .iter()
            .chain(down)
            .chain(left)
            .chain(right)
            .try_for_each(key),
        Binding::Chord { mods, key: k } => {
            if mods.is_empty() {
                return Err("a chord needs a modifier (Shift, Ctrl, Alt or Cmd)".into());
            }
            for m in mods {
                if modifier_id(m).is_none() {
                    return Err(format!("`{m}` is not a modifier (Shift, Ctrl, Alt, Cmd)"));
                }
            }
            key(k)
        }
    }
}

/// Does this kind of action take this binding?
pub fn fits(kind: Kind, b: &Binding) -> bool {
    match (kind, b) {
        (
            Kind::Button,
            Binding::Key(_) | Binding::Mouse(_) | Binding::Pad(_) | Binding::Chord { .. },
        ) => true,
        (Kind::Button, _) => false,
        (Kind::Axis, Binding::Keys { .. } | Binding::Stick(_)) => false,
        (Kind::Axis, _) => true,
        (Kind::Vec2, _) => true,
    }
}

/// Does a dead zone or an invert mean something for this kind?
pub fn has_analog(kind: Kind) -> bool {
    kind != Kind::Button
}

/// What a binding says, for a row.
pub fn describe(b: &Binding) -> String {
    let keys = |ks: &[String]| {
        ks.iter()
            .map(|k| key_label(k))
            .collect::<Vec<_>>()
            .join(" ")
    };
    match b {
        Binding::Key(n) => format!("Key {}", key_label(n)),
        Binding::Mouse(n) => format!("Mouse {n}"),
        Binding::Pad(n) => format!("Pad {}", spaced(n)),
        Binding::PadAxis(n) => format!("Pad axis {}", spaced(n)),
        Binding::Stick(n) => format!("{n} stick"),
        Binding::Wheel(n) => wheel_label(n).into(),
        Binding::KeyAxis { neg, pos } => format!("Keys {} | {}", keys(neg), keys(pos)),
        Binding::Keys {
            up,
            down,
            left,
            right,
        } => format!(
            "Keys up {} · down {} · left {} · right {}",
            keys(up),
            keys(down),
            keys(left),
            keys(right)
        ),
        Binding::Chord { mods, key } => chord_label(mods, key),
    }
}

/// The wheel as it reads on screen.
pub fn wheel_label(n: &str) -> &'static str {
    if n == "X" {
        "Mouse wheel, sideways"
    } else {
        "Mouse wheel"
    }
}

/// `Shift + W`: a chord as it reads on screen.
pub fn chord_label(mods: &[String], key: &str) -> String {
    let mut ids: Vec<usize> = mods.iter().filter_map(|m| modifier_id(m)).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut s = String::new();
    for i in ids {
        s.push_str(MODIFIERS[i]);
        s.push_str(" + ");
    }
    s.push_str(&key_label(key));
    s
}

/// The single inputs a binding listens to, as ids (`key:KeyW`, `pad:South`): what two actions can
/// share.
pub fn inputs_of(b: &Binding) -> Vec<String> {
    let keys = |ks: &[String]| ks.iter().map(|k| format!("key:{}", key_id(k))).collect();
    match b {
        Binding::Key(n) => vec![format!("key:{}", key_id(n))],
        Binding::Mouse(n) => vec![format!("mouse:{n}")],
        Binding::Pad(n) => vec![format!("pad:{n}")],
        Binding::PadAxis(n) => vec![format!("padaxis:{n}")],
        Binding::Stick(n) => vec![format!("stick:{n}")],
        Binding::Wheel(n) => vec![format!("wheel:{n}")],
        Binding::KeyAxis { neg, pos } => {
            let mut v: Vec<String> = keys(neg);
            v.extend(keys(pos));
            v
        }
        Binding::Keys {
            up,
            down,
            left,
            right,
        } => {
            let mut v: Vec<String> = keys(up);
            v.extend(keys(down));
            v.extend(keys(left));
            v.extend(keys(right));
            v
        }
        Binding::Chord { mods, key } => vec![chord_id(mods, key)],
    }
}

/// The id of a chord (`chord:Shift+KeyW`): modifiers in the written order, the key by full name.
pub fn chord_id(mods: &[String], key: &str) -> String {
    let mut ids: Vec<usize> = mods.iter().filter_map(|m| modifier_id(m)).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut s = String::from("chord:");
    for i in ids {
        s.push_str(MODIFIERS[i]);
        s.push('+');
    }
    s.push_str(&key_id(key));
    s
}

/// An input that two or more actions listen to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// `key:KeyW`.
    pub input: String,
    /// The context both actions are in (empty: the default one).
    pub context: String,
    /// What it is called (`W`).
    pub label: String,
    /// The actions that use it, in file order.
    pub actions: Vec<String>,
}

/// Every input bound to two different actions of the same context (the same key may drive `fire`
/// in `game` and `accept` in `menu`).
pub fn conflicts(map: &InputMap) -> Vec<Conflict> {
    let mut by: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for a in &map.actions {
        for b in &a.bindings {
            for i in inputs_of(b) {
                let v = by.entry((a.context.clone(), i)).or_default();
                if !v.contains(&a.name) {
                    v.push(a.name.clone());
                }
            }
        }
    }
    by.into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|((context, input), actions)| Conflict {
            label: input_label(&input),
            input,
            context,
            actions,
        })
        .collect()
}

/// `key:KeyW` as `W`, `pad:South` as `Pad South`.
pub fn input_label(id: &str) -> String {
    match id.split_once(':') {
        Some(("key", n)) => key_label(n),
        Some(("mouse", n)) => format!("Mouse {n}"),
        Some(("pad", n)) => format!("Pad {}", spaced(n)),
        Some(("padaxis", n)) => format!("Pad axis {}", spaced(n)),
        Some(("stick", n)) => format!("{n} stick"),
        Some(("chord", n)) => {
            let mut parts: Vec<&str> = n.split('+').collect();
            let key = parts.pop().unwrap_or_default();
            let mods: Vec<String> = parts.into_iter().map(String::from).collect();
            chord_label(&mods, key)
        }
        _ => id.to_string(),
    }
}

/// The conflicts an action takes part in.
pub fn conflicts_of<'a>(all: &'a [Conflict], action: &str) -> Vec<&'a Conflict> {
    all.iter()
        .filter(|c| c.actions.iter().any(|a| a == action))
        .collect()
}

// ---- finding the pieces of the text ------------------------------------------------------------

/// Where the parts of one action are in the text.
#[derive(Clone, Debug, Default)]
pub struct ActionSpan {
    /// `( .. )`.
    pub whole: Range<usize>,
    /// The value of each field (`"fire"`, `Button`, `[..]`), by field name.
    pub fields: Vec<(String, Range<usize>)>,
    /// Where a new field goes: after the last one.
    pub tail: usize,
}

impl ActionSpan {
    pub fn field(&self, name: &str) -> Option<&Range<usize>> {
        self.fields.iter().find(|(n, _)| n == name).map(|(_, r)| r)
    }
}

/// The text of the map, cut up: where each action and each field is.
#[derive(Clone, Debug, Default)]
pub struct Spans {
    /// Between the `[` and the `]` of `actions`.
    pub list: Range<usize>,
    pub actions: Vec<ActionSpan>,
}

struct Scan<'a> {
    s: &'a [u8],
    i: usize,
}

impl Scan<'_> {
    /// Skips whitespace and comments.
    fn ws(&mut self) {
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.s[self.i..].starts_with(b"//") {
                while self.i < self.s.len() && self.s[self.i] != b'\n' {
                    self.i += 1;
                }
            } else if self.s[self.i..].starts_with(b"/*") {
                let mut depth = 1;
                self.i += 2;
                while self.i < self.s.len() && depth > 0 {
                    if self.s[self.i..].starts_with(b"/*") {
                        depth += 1;
                        self.i += 2;
                    } else if self.s[self.i..].starts_with(b"*/") {
                        depth -= 1;
                        self.i += 2;
                    } else {
                        self.i += 1;
                    }
                }
            } else {
                return;
            }
        }
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn ident(&mut self) -> Option<String> {
        let st = self.i;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            self.i += 1;
        }
        (self.i > st).then(|| String::from_utf8_lossy(&self.s[st..self.i]).into_owned())
    }
    /// Skips one value: a string, a number, an identifier, a bracketed group, with what follows an
    /// identifier (`Key("A")`).
    fn value(&mut self) -> Result<(), String> {
        match self.peek() {
            Some(b'"') => {
                self.i += 1;
                while let Some(c) = self.peek() {
                    self.i += 1;
                    if c == b'\\' {
                        self.i += 1;
                    } else if c == b'"' {
                        return Ok(());
                    }
                }
                Err("a string does not end".into())
            }
            Some(b'(' | b'[' | b'{') => {
                let mut depth = 0usize;
                while let Some(c) = self.peek() {
                    match c {
                        b'"' => self.value()?,
                        b'/' if self.s[self.i..].starts_with(b"//")
                            || self.s[self.i..].starts_with(b"/*") =>
                        {
                            self.ws()
                        }
                        b'(' | b'[' | b'{' => {
                            depth += 1;
                            self.i += 1;
                        }
                        b')' | b']' | b'}' => {
                            depth -= 1;
                            self.i += 1;
                            if depth == 0 {
                                return Ok(());
                            }
                        }
                        _ => self.i += 1,
                    }
                }
                Err("a bracket does not close".into())
            }
            Some(_) => {
                // a word or a number, then maybe its payload `(..)`
                let st = self.i;
                while self.peek().is_some_and(|c| {
                    !c.is_ascii_whitespace() && !matches!(c, b',' | b')' | b']' | b'}' | b'(')
                }) {
                    self.i += 1;
                }
                if self.i == st {
                    return Err(format!("unexpected `{}`", self.s[st] as char));
                }
                if self.peek() == Some(b'(') {
                    self.value()?;
                }
                Ok(())
            }
            None => Err("the file ends inside a value".into()),
        }
    }
}

/// Cuts the text into its actions and their fields. The text must hold `actions: [ (..), .. ]`.
pub fn spans(text: &str) -> Result<Spans, String> {
    let mut sc = Scan {
        s: text.as_bytes(),
        i: 0,
    };
    sc.ws();
    // an optional struct name, then the outer parentheses
    if sc.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
        sc.ident();
        sc.ws();
    }
    if sc.peek() != Some(b'(') {
        return Err("the map is `( actions: [ .. ] )`".into());
    }
    sc.i += 1;
    loop {
        sc.ws();
        match sc.peek() {
            Some(b')') | None => return Err("the map has no `actions` list".into()),
            _ => {}
        }
        let name = sc.ident().ok_or("expected a field name")?;
        sc.ws();
        if sc.peek() != Some(b':') {
            return Err(format!("expected `:` after `{name}`"));
        }
        sc.i += 1;
        sc.ws();
        if name == "actions" {
            break;
        }
        sc.value()?;
        sc.ws();
        if sc.peek() == Some(b',') {
            sc.i += 1;
        }
    }
    if sc.peek() != Some(b'[') {
        return Err("`actions` is a list `[ .. ]`".into());
    }
    sc.i += 1;
    let list_start = sc.i;
    let mut out = Spans {
        list: list_start..list_start,
        actions: Vec::new(),
    };
    loop {
        sc.ws();
        match sc.peek() {
            Some(b']') => {
                out.list.end = sc.i;
                return Ok(out);
            }
            Some(b'(') => {}
            Some(b',') => {
                sc.i += 1;
                continue;
            }
            _ => return Err("an action is `( name: .., kind: .., bindings: [..] )`".into()),
        }
        let start = sc.i;
        sc.i += 1;
        let mut a = ActionSpan::default();
        loop {
            sc.ws();
            match sc.peek() {
                Some(b')') => {
                    a.tail = a.fields.last().map_or(sc.i, |(_, r)| r.end);
                    sc.i += 1;
                    break;
                }
                Some(b',') => {
                    sc.i += 1;
                    continue;
                }
                None => return Err("an action does not close".into()),
                _ => {}
            }
            let f = sc.ident().ok_or("expected a field name")?;
            sc.ws();
            if sc.peek() != Some(b':') {
                return Err(format!("expected `:` after `{f}`"));
            }
            sc.i += 1;
            sc.ws();
            let v0 = sc.i;
            sc.value()?;
            a.fields.push((f, v0..sc.i));
        }
        a.whole = start..sc.i;
        out.actions.push(a);
    }
}

// ---- rendering ---------------------------------------------------------------------------------

fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn list(ks: &[String]) -> String {
    format!(
        "[{}]",
        ks.iter().map(|k| q(k)).collect::<Vec<_>>().join(", ")
    )
}

/// One binding as the file writes it.
pub fn render_binding(b: &Binding) -> String {
    match b {
        Binding::Key(n) => format!("Key({})", q(n)),
        Binding::Mouse(n) => format!("Mouse({})", q(n)),
        Binding::Pad(n) => format!("Pad({})", q(n)),
        Binding::PadAxis(n) => format!("PadAxis({})", q(n)),
        Binding::Stick(n) => format!("Stick({})", q(n)),
        Binding::Wheel(n) => format!("Wheel({})", q(n)),
        Binding::KeyAxis { neg, pos } => {
            format!("KeyAxis(neg: {}, pos: {})", list(neg), list(pos))
        }
        Binding::Keys {
            up,
            down,
            left,
            right,
        } => format!(
            "Keys(up: {}, down: {}, left: {}, right: {})",
            list(up),
            list(down),
            list(left),
            list(right)
        ),
        Binding::Chord { mods, key } => format!("Chord(mods: {}, key: {})", list(mods), q(key)),
    }
}

/// The list of bindings: on a line, or one to a line at `indent` when `multiline`.
pub fn render_bindings(bs: &[Binding], multiline: bool, indent: &str) -> String {
    if bs.is_empty() {
        return "[]".into();
    }
    if multiline {
        let mut s = String::from("[\n");
        for b in bs {
            s.push_str(&format!("{indent}    {},\n", render_binding(b)));
        }
        s.push_str(indent);
        s.push(']');
        s
    } else {
        format!(
            "[{}]",
            bs.iter().map(render_binding).collect::<Vec<_>>().join(", ")
        )
    }
}

fn num(v: f32) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') {
        s
    } else {
        format!("{s}.0")
    }
}

/// A new action as one line.
pub fn render_action(a: &Action) -> String {
    let mut s = format!(
        "(name: {}, kind: {}, bindings: {}",
        q(&a.name),
        a.kind.name(),
        render_bindings(&a.bindings, false, "")
    );
    if let Some(d) = a.deadzone {
        s.push_str(&format!(", deadzone: Some({})", num(d)));
    }
    if a.invert {
        s.push_str(", invert: true");
    }
    if !a.context.is_empty() {
        s.push_str(&format!(", context: {}", q(&a.context)));
    }
    s.push(')');
    s
}

// ---- edits -------------------------------------------------------------------------------------

fn splice(text: &str, r: Range<usize>, with: &str) -> String {
    format!("{}{}{}", &text[..r.start], with, &text[r.end..])
}

fn line_indent(text: &str, at: usize) -> String {
    let st = text[..at].rfind('\n').map_or(0, |i| i + 1);
    text[st..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn span_of(text: &str, i: usize) -> Result<ActionSpan, String> {
    spans(text)?
        .actions
        .get(i)
        .cloned()
        .ok_or_else(|| format!("no action number {i}"))
}

/// Is `name` fit for an action (letters, digits and `_`, a letter first) and free?
pub fn check_name(map: &InputMap, name: &str, except: Option<usize>) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("An action needs a name.".into());
    }
    if !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || !n.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
    {
        return Err("A name is letters, digits and underscores, and starts with a letter.".into());
    }
    let v = variant_name(n);
    if map
        .actions
        .iter()
        .enumerate()
        .any(|(i, a)| Some(i) != except && variant_name(&a.name) == v)
    {
        return Err(format!("There is already an action `{n}` (`Action::{v}`)."));
    }
    Ok(())
}

pub fn rename(text: &str, i: usize, to: &str) -> Result<String, String> {
    let sp = span_of(text, i)?;
    let r = sp.field("name").ok_or("the action has no name")?.clone();
    Ok(splice(text, r, &q(to)))
}

pub fn set_kind(text: &str, i: usize, kind: Kind) -> Result<String, String> {
    let sp = span_of(text, i)?;
    let r = sp.field("kind").ok_or("the action has no kind")?.clone();
    Ok(splice(text, r, kind.name()))
}

pub fn set_bindings(text: &str, i: usize, bs: &[Binding]) -> Result<String, String> {
    let sp = span_of(text, i)?;
    match sp.field("bindings") {
        Some(r) => {
            let old = &text[r.clone()];
            let multi = old.contains('\n');
            let indent = line_indent(text, r.start);
            Ok(splice(
                text,
                r.clone(),
                &render_bindings(bs, multi, &indent),
            ))
        }
        None => Ok(splice(
            text,
            sp.tail..sp.tail,
            &format!(", bindings: {}", render_bindings(bs, false, "")),
        )),
    }
}

/// Sets, changes or takes away an optional field (`deadzone: 0.2`, `invert: true`).
fn set_optional(
    text: &str,
    i: usize,
    field: &str,
    value: Option<String>,
) -> Result<String, String> {
    let sp = span_of(text, i)?;
    match (sp.field(field), value) {
        (Some(r), Some(v)) => Ok(splice(text, r.clone(), &v)),
        (None, Some(v)) => Ok(splice(text, sp.tail..sp.tail, &format!(", {field}: {v}"))),
        (Some(r), None) => {
            // from the end of the previous field's value to the end of this one
            let k = sp.fields.iter().position(|(n, _)| n == field).unwrap_or(0);
            let from = if k > 0 {
                sp.fields[k - 1].1.end
            } else {
                r.start
            };
            let mut to = r.end;
            if k == 0 {
                // the first field: take its comma too
                let rest = &text[to..];
                to += rest.len() - rest.trim_start().len();
                if text[to..].starts_with(',') {
                    to += 1;
                }
                let rest = &text[to..];
                to += rest.len() - rest.trim_start_matches([' ', '\t']).len();
            }
            Ok(splice(text, from..to, ""))
        }
        (None, None) => Ok(text.to_string()),
    }
}

pub fn set_deadzone(text: &str, i: usize, dz: Option<f32>) -> Result<String, String> {
    set_optional(text, i, "deadzone", dz.map(|d| format!("Some({})", num(d))))
}

/// Puts an action in a context (`context: "menu"`); an empty one takes the field away.
pub fn set_context(text: &str, i: usize, context: &str) -> Result<String, String> {
    let c = context.trim();
    if c.chars()
        .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
    {
        return Err(format!(
            "`{c}` is not a context name (letters, digits, `_` and `-`)"
        ));
    }
    set_optional(text, i, "context", (!c.is_empty()).then(|| q(c)))
}

/// Renames a context: every action in `from` goes to `to` (one text, so one undo step). `to` may
/// not be a context the map already uses (that would merge two, and their keys may conflict).
pub fn rename_context(text: &str, map: &InputMap, from: &str, to: &str) -> Result<String, String> {
    let (from, to) = (from.trim(), to.trim());
    if to.is_empty() {
        return Err("a context needs a name".into());
    }
    if from == to {
        return Ok(text.to_string());
    }
    if map.actions.iter().any(|a| a.context == to) {
        return Err(format!("`{to}` is already a context of this map"));
    }
    let mut out = text.to_string();
    for (i, a) in map.actions.iter().enumerate() {
        if a.context == from {
            out = set_context(&out, i, to)?;
        }
    }
    Ok(out)
}

/// The action list as a tree: the contexts in the order they first appear in the file (then the
/// `extra` ones nobody uses yet, as they were added), each with the indices of its actions, and the
/// default context (`""`, shown as "(none)") last. The default group is there when it has actions
/// or when any named context exists (it is where an action is dragged to leave one).
pub fn groups(map: &InputMap, extra: &[String]) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, a) in map.actions.iter().enumerate() {
        if a.context.is_empty() {
            continue;
        }
        match out.iter_mut().find(|(c, _)| *c == a.context) {
            Some((_, v)) => v.push(i),
            None => out.push((a.context.clone(), vec![i])),
        }
    }
    for e in extra {
        if !e.is_empty() && !out.iter().any(|(c, _)| c == e) {
            out.push((e.clone(), vec![]));
        }
    }
    let none: Vec<usize> = map
        .actions
        .iter()
        .enumerate()
        .filter(|(_, a)| a.context.is_empty())
        .map(|(i, _)| i)
        .collect();
    if !none.is_empty() || !out.is_empty() {
        out.push((String::new(), none));
    }
    out
}

/// The contexts the map uses, sorted, without the default one.
pub fn contexts(map: &InputMap) -> Vec<String> {
    let mut v: Vec<String> = map
        .actions
        .iter()
        .filter(|a| !a.context.is_empty())
        .map(|a| a.context.clone())
        .collect();
    v.sort();
    v.dedup();
    v
}

pub fn set_invert(text: &str, i: usize, on: bool) -> Result<String, String> {
    set_optional(text, i, "invert", on.then(|| "true".to_string()))
}

pub fn add_action(text: &str, a: &Action) -> Result<String, String> {
    let sp = spans(text)?;
    let line = render_action(a);
    match sp.actions.last() {
        Some(last) => {
            let indent = line_indent(text, last.whole.start);
            // after the last action's comma, or put one there
            let rest = &text[last.whole.end..];
            let ws = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            let (at, comma) = if rest[ws..].starts_with(',') {
                (last.whole.end + ws + 1, "")
            } else {
                (last.whole.end, ",")
            };
            // a comment after the comma stays on its line: go to the end of that line
            let eol = text[at..].find('\n').map_or(text.len(), |k| at + k);
            let tail = &text[at..eol];
            let at = if tail.trim().is_empty() || tail.trim_start().starts_with("//") {
                eol
            } else {
                at
            };
            Ok(splice(text, at..at, &format!("{comma}\n{indent}{line},")))
        }
        None => {
            let at = sp.list.start;
            let close = sp.list.end;
            let multiline = text[at..close].contains('\n');
            let outer = line_indent(text, at);
            let insert = if multiline {
                format!("\n{outer}    {line},\n{outer}")
            } else {
                line
            };
            Ok(splice(text, at..close, &insert))
        }
    }
}

pub fn remove_action(text: &str, i: usize) -> Result<String, String> {
    let sp = span_of(text, i)?;
    let mut from = sp.whole.start;
    let mut to = sp.whole.end;
    if text[to..].starts_with(',') {
        to += 1;
    }
    // the whole line when nothing else is on it
    let ls = text[..from].rfind('\n').map_or(0, |k| k + 1);
    let le = text[to..].find('\n').map_or(text.len(), |k| to + k);
    if text[ls..from].trim().is_empty() && text[to..le].trim().is_empty() {
        from = ls;
        to = (le + 1).min(text.len());
    }
    Ok(splice(text, from..to, ""))
}

// ---- scripts -----------------------------------------------------------------------------------

/// Where a script says `Action::Fire`: byte offsets of the whole `Action::Fire`.
pub fn action_uses(script: &str, variant: &str) -> Vec<Range<usize>> {
    let pat = format!("Action::{variant}");
    let b = script.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(k) = script[from..].find(&pat) {
        let at = from + k;
        let end = at + pat.len();
        let before_ok = at == 0 || !ident(b[at - 1]);
        let after_ok = end >= b.len() || !ident(b[end]);
        if before_ok && after_ok {
            out.push(at..end);
        }
        from = end;
    }
    out
}

/// `script` with every `Action::Old` as `Action::New`, and how many there were.
pub fn rename_in_script(script: &str, old: &str, new: &str) -> (String, usize) {
    let uses = action_uses(script, old);
    let mut s = script.to_string();
    for r in uses.iter().rev() {
        s.replace_range(r.clone(), &format!("Action::{new}"));
    }
    (s, uses.len())
}

/// The line (from 1) of a byte offset, and the text of that line.
pub fn line_of(text: &str, at: usize) -> (usize, String) {
    let n = text[..at].matches('\n').count() + 1;
    let st = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let en = text[at..].find('\n').map_or(text.len(), |i| at + i);
    (n, text[st..en].trim().to_string())
}

// ---- the local preview -------------------------------------------------------------------------

/// What the devices say right now: the Studio's own keyboard, mouse and gamepad.
#[derive(Clone, Debug, Default)]
pub struct Devices {
    /// Full names (`KeyW`, `Space`) of the keys held.
    pub keys: Vec<String>,
    pub mouse: Vec<String>,
    pub pad_buttons: Vec<String>,
    /// `LeftStickX` and so on, -1 to 1.
    pub pad_axes: Vec<(String, f32)>,
}

/// An action's value as the game would read it from these devices: `(x, y, pressed)`.
/// The same rules as `bevy_gobo::input` (strongest binding wins, a dead zone, `invert`).
pub fn evaluate(a: &Action, d: &Devices) -> (f32, f32, bool) {
    evaluate_with(a, d, &taken_keys(std::slice::from_ref(a), d))
}

/// The keys the chords of these actions hold in these devices (full names): the plain bindings of
/// them stay quiet while a chord is down (Shift+W is not W).
pub fn taken_keys(actions: &[Action], d: &Devices) -> Vec<String> {
    let modifier_down = |i: usize| d.keys.iter().any(|k| modifier_of_key(k) == Some(i));
    let mut v = Vec::new();
    for a in actions {
        for b in &a.bindings {
            if let Binding::Chord { mods, key } = b {
                let want: Vec<usize> = mods.iter().filter_map(|m| modifier_id(m)).collect();
                let id = key_id(key);
                if d.keys.contains(&id) && (0..4).all(|i| modifier_down(i) == want.contains(&i)) {
                    v.push(id);
                }
            }
        }
    }
    v
}

/// [`evaluate`] with the keys other actions' chords hold ([`taken_keys`] of the whole map).
pub fn evaluate_with(a: &Action, d: &Devices, taken: &[String]) -> (f32, f32, bool) {
    let dz = a.deadzone.unwrap_or(0.15);
    let held = |n: &str| d.keys.iter().any(|k| *k == key_id(n));
    let modifier_down = |i: usize| d.keys.iter().any(|k| modifier_of_key(k) == Some(i));
    // a chord is down with its key and exactly its modifiers
    let chord_down = |mods: &[String], k: &str| {
        let want: Vec<usize> = mods.iter().filter_map(|m| modifier_id(m)).collect();
        held(k) && (0..4).all(|i| modifier_down(i) == want.contains(&i))
    };
    let key = |n: &String| held(n) && !taken.contains(&key_id(n));
    let any = |ns: &[String]| ns.iter().any(key);
    let axis = |n: &str| {
        let v = d
            .pad_axes
            .iter()
            .find(|(k, _)| k == n)
            .map_or(0.0, |(_, v)| *v);
        if v.abs() < dz { 0.0 } else { v }
    };
    let stick = |n: &str| {
        let (x, y) = if n == "Left" {
            (axis("LeftStickX"), axis("LeftStickY"))
        } else {
            (axis("RightStickX"), axis("RightStickY"))
        };
        (x, y)
    };
    let f = |b: bool| if b { 1.0 } else { 0.0 };
    let x_of = |b: &Binding| -> f32 {
        match b {
            Binding::Key(n) => f(key(n)),
            Binding::Mouse(n) => f(d.mouse.contains(n)),
            Binding::Pad(n) => f(d.pad_buttons.contains(n)),
            Binding::PadAxis(n) => axis(n),
            Binding::KeyAxis { neg, pos } => f(any(pos)) - f(any(neg)),
            Binding::Stick(n) => stick(n).0,
            // it is over in one frame: there is nothing to show as held
            Binding::Wheel(_) => 0.0,
            Binding::Keys { left, right, .. } => f(any(right)) - f(any(left)),
            Binding::Chord { mods, key } => f(chord_down(mods, key)),
        }
    };
    let mut best = (0.0f32, 0.0f32);
    let len = |v: (f32, f32)| (v.0 * v.0 + v.1 * v.1).sqrt();
    for b in &a.bindings {
        let v = match a.kind {
            Kind::Vec2 => match b {
                Binding::Keys {
                    up,
                    down,
                    left,
                    right,
                } => {
                    let v = (f(any(right)) - f(any(left)), f(any(up)) - f(any(down)));
                    let l = len(v);
                    if l > 1.0 { (v.0 / l, v.1 / l) } else { v }
                }
                Binding::Stick(n) => stick(n),
                other => (x_of(other), 0.0),
            },
            Kind::Axis => (x_of(b), 0.0),
            Kind::Button => (x_of(b).abs().min(1.0), 0.0),
        };
        if len(v) > len(best) {
            best = v;
        }
    }
    if a.invert {
        match a.kind {
            // `0.0 - x`, not `-x`: an idle axis stays +0.0
            Kind::Axis => best.0 = 0.0 - best.0,
            Kind::Vec2 => best.1 = 0.0 - best.1,
            Kind::Button => {}
        }
    }
    let pressed = match a.kind {
        Kind::Button => best.0 > 0.5,
        _ => len(best) > 0.5,
    };
    (best.0, best.1, pressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOLLEY: &str = r#"// Volley's controls.
(
    actions: [
        (name: "move", kind: Axis, bindings: [
            KeyAxis(neg: ["A", "ArrowLeft"], pos: ["D", "ArrowRight"]),
            PadAxis("LeftStickX"),
            Pad("DPadLeft"),
        ]),
        (name: "fire", kind: Button, bindings: [Key("Space"), Pad("South")]),
        (name: "restart", kind: Button, bindings: [Key("R"), Pad("North")]), // r
        (name: "pause", kind: Button, bindings: [Key("P"), Pad("Start")]),
    ],
)
"#;

    #[test]
    fn reads_the_volley_map() {
        let m = InputMap::read(VOLLEY).unwrap();
        assert_eq!(m.actions.len(), 4);
        assert_eq!(m.actions[0].kind, Kind::Axis);
        assert_eq!(m.actions[1].bindings.len(), 2);
        let sp = spans(VOLLEY).unwrap();
        assert_eq!(sp.actions.len(), 4);
        assert_eq!(
            &VOLLEY[sp.actions[1].field("kind").unwrap().clone()],
            "Button"
        );
    }

    #[test]
    fn a_bad_map_says_what() {
        assert!(
            InputMap::read("(actions: [(name: \"a\", kind: Button, bindings: [Key(\"Nope\")])])")
                .unwrap_err()
                .contains("not a key")
        );
        assert!(
            InputMap::read("(actions: [(name: \"a\", kind: Button), (name: \"A\", kind: Axis)])")
                .unwrap_err()
                .contains("two actions")
        );
    }

    #[test]
    fn rename_touches_only_the_name() {
        let t = rename(VOLLEY, 1, "shoot").unwrap();
        assert_eq!(t.replace("\"shoot\"", "\"fire\""), VOLLEY);
    }

    #[test]
    fn bindings_keep_their_layout() {
        let m = InputMap::read(VOLLEY).unwrap();
        let mut bs = m.actions[1].bindings.clone();
        bs.push(Binding::Pad("South".into()));
        bs.push(Binding::Mouse("Left".into()));
        let t = set_bindings(VOLLEY, 1, &bs).unwrap();
        assert!(
            t.contains(r#"bindings: [Key("Space"), Pad("South"), Pad("South"), Mouse("Left")]),"#)
        );
        // the multi-line action stays multi-line
        let mut bs = m.actions[0].bindings.clone();
        bs.pop();
        let t = set_bindings(VOLLEY, 0, &bs).unwrap();
        assert!(t.contains("            PadAxis(\"LeftStickX\"),\n        ]),"));
        assert!(!t.contains("DPadLeft"));
        assert!(InputMap::read(&t).is_ok());
    }

    #[test]
    fn add_and_remove_an_action() {
        let a = Action {
            name: "dash".into(),
            kind: Kind::Button,
            bindings: vec![Binding::Key("ShiftLeft".into())],
            deadzone: None,
            invert: false,
            context: String::new(),
        };
        let t = add_action(VOLLEY, &a).unwrap();
        let m = InputMap::read(&t).unwrap();
        assert_eq!(m.actions.len(), 5);
        assert_eq!(m.actions[4], a);
        assert!(t.contains(
            "        (name: \"dash\", kind: Button, bindings: [Key(\"ShiftLeft\")]),\n    ],"
        ));
        // the comment after "restart" stays on its line
        assert!(t.contains("Pad(\"North\")]), // r\n"));
        let back = remove_action(&t, 4).unwrap();
        assert_eq!(back, VOLLEY);
        let t = remove_action(VOLLEY, 2).unwrap();
        assert!(!t.contains("restart") && InputMap::read(&t).unwrap().actions.len() == 3);
    }

    #[test]
    fn add_into_an_empty_map() {
        let a = Action {
            name: "go".into(),
            kind: Kind::Button,
            bindings: vec![],
            deadzone: None,
            invert: false,
            context: String::new(),
        };
        let t = add_action("(\n    actions: [\n    ],\n)\n", &a).unwrap();
        assert_eq!(InputMap::read(&t).unwrap().actions[0].name, "go");
        let t = add_action("(actions: [])", &a).unwrap();
        assert_eq!(InputMap::read(&t).unwrap().actions.len(), 1);
    }

    #[test]
    fn deadzone_and_invert() {
        let t = set_deadzone(VOLLEY, 0, Some(0.2)).unwrap();
        assert_eq!(InputMap::read(&t).unwrap().actions[0].deadzone, Some(0.2));
        let t2 = set_deadzone(&t, 0, Some(0.3)).unwrap();
        assert_eq!(InputMap::read(&t2).unwrap().actions[0].deadzone, Some(0.3));
        let t3 = set_invert(&t2, 0, true).unwrap();
        assert!(InputMap::read(&t3).unwrap().actions[0].invert);
        let t4 = set_invert(&set_deadzone(&t3, 0, None).unwrap(), 0, false).unwrap();
        assert_eq!(t4, VOLLEY);
    }

    #[test]
    fn conflicts_are_found() {
        let t = set_bindings(
            VOLLEY,
            2,
            &[Binding::Key("Space".into()), Binding::Key("R".into())],
        )
        .unwrap();
        let m = InputMap::read(&t).unwrap();
        let c = conflicts(&m);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].label, "Space");
        assert_eq!(c[0].actions, vec!["fire", "restart"]);
        assert!(conflicts(&InputMap::read(VOLLEY).unwrap()).is_empty());
        // W and KeyW are one key
        assert_eq!(key_id("W"), key_id("KeyW"));
    }

    #[test]
    fn conflicts_count_within_a_context() {
        let t = set_bindings(
            VOLLEY,
            2,
            &[Binding::Key("Space".into()), Binding::Key("R".into())],
        )
        .unwrap();
        // fire (Space) and restart (Space) in the default context: a conflict
        assert_eq!(conflicts(&InputMap::read(&t).unwrap()).len(), 1);
        // restart into "menu": no longer one
        let t = set_context(&t, 2, "menu").unwrap();
        assert!(t.contains("context: \"menu\""));
        let m = InputMap::read(&t).unwrap();
        assert_eq!(m.actions[2].context, "menu");
        assert!(conflicts(&m).is_empty());
        assert_eq!(contexts(&m), vec!["menu"]);
        // and into the same context again: a conflict that names it
        let t = set_context(&t, 1, "menu").unwrap();
        let c = conflicts(&InputMap::read(&t).unwrap());
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].context, "menu");
        // back to none takes the field away
        let t = set_context(&set_context(&t, 1, "").unwrap(), 2, "").unwrap();
        assert_eq!(t.matches("context").count(), 0);
        assert!(set_context(&t, 0, "a b").is_err());
        // a context survives render_action
        assert!(
            render_action(
                &InputMap::read(&set_context(VOLLEY, 0, "game").unwrap())
                    .unwrap()
                    .actions[0]
            )
            .contains("context: \"game\"")
        );
    }

    #[test]
    fn contexts_group_rename_and_default_last() {
        let t = set_context(&set_context(VOLLEY, 0, "game").unwrap(), 1, "menu").unwrap();
        let t = set_context(&t, 2, "game").unwrap();
        let m = InputMap::read(&t).unwrap();
        let g = groups(&m, &["empty".to_string()]);
        let names: Vec<&str> = g.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(
            names,
            ["game", "menu", "empty", ""],
            "first appearance, extras, default last"
        );
        assert_eq!(g[0].1, vec![0, 2]);
        assert!(g[2].1.is_empty());
        // the default group exists as a drop target as soon as a context does
        let none = InputMap::read(VOLLEY).unwrap();
        assert_eq!(groups(&none, &[]).len(), 1);
        // rename moves every action of it, in one text
        let r = rename_context(&t, &m, "game", "play").unwrap();
        let m2 = InputMap::read(&r).unwrap();
        assert_eq!(m2.actions[0].context, "play");
        assert_eq!(m2.actions[2].context, "play");
        assert_eq!(m2.actions[1].context, "menu");
        assert!(
            rename_context(&t, &m, "game", "menu").is_err(),
            "no merging"
        );
        assert!(rename_context(&t, &m, "game", "a b").is_err());
        assert!(rename_context(&t, &m, "game", "").is_err());
    }

    #[test]
    fn script_uses() {
        let s = "if input::just_pressed(Action::Fire) { x(Action::FireBig); MyAction::Fire }";
        assert_eq!(action_uses(s, "Fire").len(), 1);
        let (t, n) = rename_in_script(s, "Fire", "Shoot");
        assert_eq!(n, 1);
        assert!(t.contains("Action::Shoot)") && t.contains("Action::FireBig"));
    }

    #[test]
    fn names() {
        let m = InputMap::read(VOLLEY).unwrap();
        assert!(check_name(&m, "fire", None).is_err());
        assert!(check_name(&m, "Fire", Some(0)).is_err());
        assert!(check_name(&m, "fire", Some(1)).is_ok());
        assert!(check_name(&m, "bad name", None).is_err());
        assert!(check_name(&m, "dash", None).is_ok());
        assert_eq!(key_spelling("KeyW"), "W");
        assert_eq!(key_spelling("Digit3"), "3");
        assert_eq!(key_spelling("Space"), "Space");
    }

    #[test]
    fn the_preview_reads_like_the_game() {
        let m = InputMap::read(VOLLEY).unwrap();
        let mut d = Devices::default();
        let mv = &m.actions[0];
        assert_eq!(evaluate(mv, &d), (0.0, 0.0, false));
        d.keys.push("KeyD".into());
        assert_eq!(evaluate(mv, &d), (1.0, 0.0, true));
        d.keys = vec!["KeyA".into()];
        assert_eq!(evaluate(mv, &d).0, -1.0);
        d.keys.clear();
        d.pad_axes.push(("LeftStickX".into(), 0.1));
        assert_eq!(evaluate(mv, &d).0, 0.0, "inside the dead zone");
        d.pad_axes = vec![("LeftStickX".into(), 0.8)];
        assert_eq!(evaluate(mv, &d).0, 0.8);
        let t = set_invert(VOLLEY, 0, true).unwrap();
        let inv = InputMap::read(&t).unwrap();
        assert_eq!(evaluate(&inv.actions[0], &d).0, -0.8);
        let fire = &m.actions[1];
        d.pad_buttons.push("South".into());
        assert_eq!(evaluate(fire, &d), (1.0, 0.0, true));
    }

    #[test]
    fn a_chord_reads_renders_checks_and_previews() {
        let text = r#"(actions: [
            (name: "move", kind: Vec2, bindings: [Keys(up: ["W"], down: ["S"], left: ["A"], right: ["D"])]),
            (name: "dash", kind: Button, bindings: [Chord(mods: ["Shift"], key: "W")]),
        ])"#;
        let m = InputMap::read(text).unwrap();
        let dash = &m.actions[1];
        assert_eq!(describe(&dash.bindings[0]), "Shift + W");
        assert_eq!(inputs_of(&dash.bindings[0]), vec!["chord:Shift+KeyW"]);
        assert_eq!(input_label("chord:Shift+Ctrl+KeyS"), "Shift + Ctrl + S");
        assert_eq!(
            render_binding(&dash.bindings[0]),
            "Chord(mods: [\"Shift\"], key: \"W\")"
        );
        assert!(fits(Kind::Button, &dash.bindings[0]));
        // the same chord and the plain key are two inputs: no conflict
        assert!(conflicts(&m).is_empty());
        assert!(
            InputMap::read(
                r#"(actions: [(name: "a", kind: Button, bindings: [Chord(mods: [], key: "W")])])"#
            )
            .is_err()
        );
        let mut d = Devices {
            keys: vec!["KeyW".into()],
            ..Default::default()
        };
        let taken = taken_keys(&m.actions, &d);
        assert!(!evaluate_with(dash, &d, &taken).2, "W alone");
        assert_eq!(evaluate_with(&m.actions[0], &d, &taken).1, 1.0, "W walks");
        d.keys.push("ShiftRight".into());
        let taken = taken_keys(&m.actions, &d);
        assert!(evaluate_with(dash, &d, &taken).2, "Shift + W");
        assert_eq!(
            evaluate_with(&m.actions[0], &d, &taken).1,
            0.0,
            "the chord took the W"
        );
        d.keys.push("ControlLeft".into());
        assert!(!evaluate(dash, &d).2, "an extra modifier breaks it");
    }
}
