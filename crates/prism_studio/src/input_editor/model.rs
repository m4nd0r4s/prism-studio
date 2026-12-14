//! The input editor's state and commands (U3).

use std::collections::HashMap;

use prism_studio_core::document::DocumentError;
use prism_studio_core::input_map::{self as im, Action, Binding, InputMap, Kind};
use prism_studio_core::kind::kinds;

use crate::commands::{Effect, StudioCommand, toast_err, toast_ok};
use crate::model::Studio;

/// What a press is waited for.
#[derive(Clone, Debug, PartialEq)]
pub struct Listen {
    pub action: String,
    /// A slot of a composite (binding number, `up`/`down`/`left`/`right`/`neg`/`pos`): the key
    /// pressed goes there. `None`: the press becomes a new binding.
    pub slot: Option<(usize, String)>,
}

/// A place a script says `Action::Fire`.
#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    /// The script's project-relative path.
    pub rel: String,
    pub line: usize,
    pub text: String,
}

/// Where the live values come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LiveSource {
    /// The Studio's own keyboard, mouse and gamepad hit the bindings.
    #[default]
    Local,
    /// The running game, over the link.
    Game,
}

/// The editor's state.
#[derive(Default)]
pub struct InputEditor {
    /// The selected action.
    pub sel: Option<String>,
    pub search: String,
    pub new_name: String,
    pub new_kind: Option<Kind>,
    pub rename_text: String,
    /// The text of the context field.
    pub context_text: String,
    /// The contexts the author closed in the tree (`""` is the default one, "(none)").
    pub collapsed: std::collections::BTreeSet<String>,
    /// Contexts added in the tree that no action is in yet (the file only knows a context by its
    /// actions, so an empty one lives until the tab goes away).
    pub extra_contexts: Vec<String>,
    /// The text of the "new context" field.
    pub ctx_new: String,
    /// The context whose header is a text field now, and what it says.
    pub ctx_rename: Option<String>,
    pub ctx_rename_text: String,
    /// The action being dragged to another context, and how far the pointer went.
    pub drag: Option<String>,
    pub drag_dist: f32,
    pub key_text: String,
    pub listen: Option<Listen>,
    /// The frame Listen started on (a press of that frame is the click that started it).
    pub listen_frame: u32,
    /// `(x, y, pressed)` per action, as the live panel shows it.
    pub live: HashMap<String, (f32, f32, bool)>,
    pub source: LiveSource,
    /// Scripts a rename changed: saved with the map.
    pub linked_scripts: Vec<String>,
    /// A warning with the places a script uses an action (after a rename that could not change
    /// them, or a delete of an action that is used).
    pub warn: Option<String>,
    pub usages: Vec<Usage>,
    /// A delete that waits for a second go because scripts use the action.
    pub confirm_delete: Option<String>,
    /// The "Add binding" popover is open.
    pub add_open: bool,
    /// What the popover's search field says.
    pub add_search: String,
    /// The binding being dragged by its grip (its index in the selected action).
    pub bdrag: Option<usize>,
    /// The card the dragged binding is over.
    pub bdrop: Option<usize>,
    /// A width (logical px) the editor is laid out in, whatever the window is: the checks narrow
    /// it to see the columns collapse.
    pub width_cap: Option<f32>,
    /// The view is rebuilt when this changes.
    pub rev: u64,
}

/// Something in the input editor.
#[derive(Clone, Debug, PartialEq)]
pub enum InputCmd {
    Select(Option<String>),
    NewKind(Kind),
    /// Adds the action the name field and the kind say.
    AddFromFields,
    Add {
        name: String,
        kind: Kind,
    },
    Delete {
        name: String,
        force: bool,
    },
    RenameFromField,
    Rename {
        from: String,
        to: String,
    },
    SetKind {
        action: String,
        kind: Kind,
    },
    AddBinding {
        action: String,
        binding: Binding,
    },
    /// The key the key field names, as a binding of the selected action.
    AddKeyFromField,
    RemoveBinding {
        action: String,
        index: usize,
    },
    SlotAdd {
        action: String,
        index: usize,
        slot: String,
        key: String,
    },
    SlotRemove {
        action: String,
        index: usize,
        slot: String,
        key: String,
    },
    SetDeadzone {
        action: String,
        value: Option<f32>,
    },
    SetInvert {
        action: String,
        on: bool,
    },
    /// Puts an action in a context (empty: the default one).
    SetContext {
        action: String,
        context: String,
    },
    SetContextFromField,
    /// Closes or opens a context in the tree.
    ToggleContext(String),
    /// Adds the context the "new context" field says (empty until an action is in it).
    AddContextFromField,
    AddContext(String),
    /// Turns a context's header into a text field (`None`: back).
    RenameContextStart(Option<String>),
    RenameContextFromField,
    RenameContext {
        from: String,
        to: String,
    },
    Listen(Option<Listen>),
    /// Opens or closes the "Add binding" popover.
    AddOpen(bool),
    /// Moves a binding of an action to another place in its list (drag by the grip).
    MoveBinding {
        action: String,
        from: usize,
        to: usize,
    },
    /// Puts a modifier on a chord binding or takes it off (a chord keeps at least one).
    ChordMod {
        action: String,
        index: usize,
        modifier: String,
    },
}

/// The slots of a composite binding, in the order a row shows them.
pub fn slots_of(b: &Binding) -> Vec<(&'static str, &Vec<String>)> {
    match b {
        Binding::KeyAxis { neg, pos } => vec![("neg", neg), ("pos", pos)],
        Binding::Keys {
            up,
            down,
            left,
            right,
        } => vec![("up", up), ("down", down), ("left", left), ("right", right)],
        _ => vec![],
    }
}

fn slot_mut<'a>(b: &'a mut Binding, slot: &str) -> Option<&'a mut Vec<String>> {
    match (b, slot) {
        (Binding::KeyAxis { neg, .. }, "neg") => Some(neg),
        (Binding::KeyAxis { pos, .. }, "pos") => Some(pos),
        (Binding::Keys { up, .. }, "up") => Some(up),
        (Binding::Keys { down, .. }, "down") => Some(down),
        (Binding::Keys { left, .. }, "left") => Some(left),
        (Binding::Keys { right, .. }, "right") => Some(right),
        _ => None,
    }
}

impl Studio {
    /// The active document when it is an input map.
    pub fn input_doc(&self) -> Option<String> {
        let d = self.session.as_ref()?.docs().active_doc()?;
        (d.kind() == Some(&kinds::INPUT_MAP)).then(|| d.rel().to_string())
    }

    /// The context an action of the active input map is in (`""` is none).
    pub fn input_context_of(&self, action: &str) -> Option<String> {
        let m = self.input_map()?.ok()?;
        m.find(action).map(|i| m.actions[i].context.clone())
    }

    /// The map of the active input document, as the document says it now.
    pub fn input_map(&self) -> Option<Result<InputMap, String>> {
        let rel = self.input_doc()?;
        let d = self.session.as_ref()?.docs().get(&rel)?;
        Some(InputMap::read(d.text()))
    }

    /// The scripts of the project: asset path, text (an open document's, else the file's).
    fn script_texts(&self) -> Vec<(String, String)> {
        let Some(s) = &self.session else {
            return vec![];
        };
        let assets: Vec<String> = s
            .with_library(|l| {
                l.files()
                    .iter()
                    .filter(|(_, i)| i.kind == kinds::SCRIPT)
                    .map(|(p, _)| p.clone())
                    .collect()
            })
            .unwrap_or_default();
        assets
            .into_iter()
            .filter_map(|a| {
                let abs = s.asset_abs(&a)?;
                let rel = s.docs().rel_of(&abs).ok()?;
                let text = match s.docs().get(&rel) {
                    Some(d) => d.text().to_string(),
                    None => std::fs::read_to_string(&abs).ok()?,
                };
                Some((rel, text))
            })
            .collect()
    }

    /// Every place a script says `Action::<variant of the action>`.
    pub fn input_usages(&self, action: &str) -> Vec<Usage> {
        let v = im::variant_name(action);
        let mut out = Vec::new();
        for (rel, text) in self.script_texts() {
            for r in im::action_uses(&text, &v) {
                let (line, t) = im::line_of(&text, r.start);
                out.push(Usage {
                    rel: rel.clone(),
                    line,
                    text: t,
                });
            }
        }
        out
    }

    /// What the game must do about the map as saved: nothing, or restart Play.
    pub fn input_notice(&self) -> Option<String> {
        if !self.linked() {
            return None;
        }
        let map = self.input_map()?.ok()?;
        match self.session.as_ref()?.play().input_live() {
            None => Some(
                "This game does not hot-reload its input map: restart Play to apply a saved change."
                    .into(),
            ),
            Some((live, _)) => {
                let names: Vec<&str> = map.actions.iter().map(|a| a.name.as_str()).collect();
                let theirs: Vec<&str> = live.iter().map(|a| a.name.as_str()).collect();
                (names != theirs).then(|| {
                    "Actions were added, removed or renamed: restart Play to apply (the scripts compile against the action names). Changed bindings apply on save."
                        .into()
                })
            }
        }
    }

    fn input_changed(&mut self) {
        self.revs.bar += 1;
        self.revs.doc += 1;
        self.input.rev += 1;
    }

    /// Applies a text edit of the map as one undo step.
    fn edit_input(
        &mut self,
        label: &str,
        fx: &mut Vec<Effect>,
        f: impl FnOnce(&str, &InputMap) -> Result<String, String>,
    ) -> bool {
        let Some(rel) = self.input_doc() else {
            return false;
        };
        let Some(s) = &mut self.session else {
            return false;
        };
        let Some(doc) = s.docs_mut().get_mut(&rel) else {
            return false;
        };
        let text = doc.text().to_string();
        let map = match InputMap::read(&text) {
            Ok(m) => m,
            Err(e) => {
                fx.push(toast_err("The action map does not read", e));
                return false;
            }
        };
        let new = match f(&text, &map) {
            Ok(t) => t,
            Err(e) => {
                fx.push(toast_err("Could not change the action map", e));
                return false;
            }
        };
        match doc.replace_text(&new, label) {
            Ok(()) => {
                self.input_changed();
                true
            }
            Err(e) => {
                fx.push(toast_err("Could not change the action map", e.to_string()));
                false
            }
        }
    }

    pub fn run_input(&mut self, cmd: InputCmd, fx: &mut Vec<Effect>) {
        match cmd {
            InputCmd::Select(a) => {
                self.input.rename_text = a.clone().unwrap_or_default();
                self.input.context_text = a
                    .as_ref()
                    .and_then(|n| {
                        let m = self.input_map()?.ok()?;
                        m.find(n).map(|i| m.actions[i].context.clone())
                    })
                    .unwrap_or_default();
                self.input.sel = a;
                self.input.listen = None;
                self.input.add_open = false;
                self.input.add_search.clear();
                self.input.confirm_delete = None;
                self.input_changed();
            }
            InputCmd::NewKind(k) => {
                self.input.new_kind = Some(k);
                self.input.rev += 1;
                self.revs.doc += 1;
            }
            InputCmd::AddFromFields => {
                let name = self.input.new_name.trim().to_string();
                let kind = self.input.new_kind.unwrap_or(Kind::Button);
                self.run_input(InputCmd::Add { name, kind }, fx);
            }
            InputCmd::Add { name, kind } => {
                let n = name.clone();
                let ok = self.edit_input(&format!("Add action {name}"), fx, |t, m| {
                    im::check_name(m, &n, None)?;
                    im::add_action(
                        t,
                        &Action {
                            name: n.clone(),
                            kind,
                            bindings: vec![],
                            deadzone: None,
                            invert: false,
                            context: String::new(),
                        },
                    )
                });
                if ok {
                    self.input.new_name.clear();
                    self.input.sel = Some(name.clone());
                    self.input.rename_text = name;
                    self.input.rev += 1;
                    self.revs.doc += 1;
                }
            }
            InputCmd::Delete { name, force } => {
                let uses = self.input_usages(&name);
                if !uses.is_empty() && !force {
                    self.input.warn = Some(format!(
                        "`Action::{}` is used in {} place{}: deleting `{name}` breaks them. Delete again to go on.",
                        im::variant_name(&name),
                        uses.len(),
                        if uses.len() == 1 { "" } else { "s" }
                    ));
                    self.input.usages = uses;
                    self.input.confirm_delete = Some(name);
                    self.input_changed();
                    return;
                }
                let n = name.clone();
                let ok = self.edit_input(&format!("Delete action {name}"), fx, |t, m| {
                    let i = m.find(&n).ok_or("no such action")?;
                    im::remove_action(t, i)
                });
                if ok {
                    if self.input.sel.as_deref() == Some(name.as_str()) {
                        self.input.sel = None;
                        self.input.rename_text.clear();
                    }
                    self.input.confirm_delete = None;
                    if uses.is_empty() {
                        self.input.warn = None;
                        self.input.usages.clear();
                    } else {
                        self.input.warn = Some(format!(
                            "`{name}` is gone but scripts still say `Action::{}`:",
                            im::variant_name(&name)
                        ));
                        self.input.usages = uses;
                    }
                    self.input.rev += 1;
                    self.revs.doc += 1;
                }
            }
            InputCmd::RenameFromField => {
                if let Some(from) = self.input.sel.clone() {
                    let to = self.input.rename_text.trim().to_string();
                    self.run_input(InputCmd::Rename { from, to }, fx);
                }
            }
            InputCmd::Rename { from, to } => self.rename_action(&from, &to, fx),
            InputCmd::SetKind { action, kind } => {
                self.edit_input(&format!("Make {action} a {}", kind.name()), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    let mut text = im::set_kind(t, i, kind)?;
                    // a binding the new kind cannot take goes (a Vec2's WASD on a button)
                    let keep: Vec<Binding> = m.actions[i]
                        .bindings
                        .iter()
                        .filter(|b| im::fits(kind, b))
                        .cloned()
                        .collect();
                    if keep.len() != m.actions[i].bindings.len() {
                        text = im::set_bindings(&text, i, &keep)?;
                    }
                    if !im::has_analog(kind) {
                        text = im::set_invert(&text, i, false)?;
                        text = im::set_deadzone(&text, i, None)?;
                    }
                    Ok(text)
                });
            }
            InputCmd::AddBinding { action, binding } => {
                let done = self.edit_input(&format!("Bind {action}"), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    im::check_binding(&binding)?;
                    let a = &m.actions[i];
                    if !im::fits(a.kind, &binding) {
                        return Err(format!(
                            "{} is not for a {} action.",
                            im::describe(&binding),
                            a.kind.name()
                        ));
                    }
                    if a.bindings.contains(&binding) {
                        return Err(format!("{} is already bound.", im::describe(&binding)));
                    }
                    let mut bs = a.bindings.clone();
                    bs.push(binding.clone());
                    im::set_bindings(t, i, &bs)
                });
                if done {
                    // the popover has done its job
                    self.input.add_open = false;
                    self.input.add_search.clear();
                    self.input.rev += 1;
                    self.revs.doc += 1;
                }
            }
            InputCmd::AddOpen(open) => {
                self.input.add_open = open;
                if !open {
                    self.input.listen = None;
                }
                self.input.rev += 1;
                self.revs.doc += 1;
            }
            InputCmd::MoveBinding { action, from, to } => {
                self.edit_input(&format!("Reorder the bindings of {action}"), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    let mut bs = m.actions[i].bindings.clone();
                    if from >= bs.len() || to >= bs.len() || from == to {
                        return Err("nothing to move".into());
                    }
                    let b = bs.remove(from);
                    bs.insert(to, b);
                    im::set_bindings(t, i, &bs)
                });
            }
            InputCmd::ChordMod {
                action,
                index,
                modifier,
            } => {
                self.edit_input(&format!("Chord of {action}"), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    let id = im::modifier_id(&modifier).ok_or("not a modifier")?;
                    let mut bs = m.actions[i].bindings.clone();
                    let Some(Binding::Chord { mods, .. }) = bs.get_mut(index) else {
                        return Err("not a chord".into());
                    };
                    if mods.iter().any(|x| im::modifier_id(x) == Some(id)) {
                        mods.retain(|x| im::modifier_id(x) != Some(id));
                        if mods.is_empty() {
                            return Err("A chord needs a modifier: remove the binding or add the key instead.".into());
                        }
                    } else {
                        mods.push(im::MODIFIERS[id].to_string());
                        mods.sort_by_key(|x| im::modifier_id(x));
                    }
                    im::set_bindings(t, i, &bs)
                });
            }
            InputCmd::AddKeyFromField => {
                if let Some(action) = self.input.sel.clone() {
                    let text = self.input.key_text.trim().to_string();
                    // `Shift+W`: modifiers, then the key
                    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
                    let key = parts.pop().unwrap_or_default().to_string();
                    let mut ids: Vec<usize> =
                        parts.iter().filter_map(|m| im::modifier_id(m)).collect();
                    ids.sort_unstable();
                    ids.dedup();
                    let chord: Vec<String> =
                        ids.iter().map(|i| im::MODIFIERS[*i].to_string()).collect();
                    if parts.iter().any(|m| im::modifier_id(m).is_none()) {
                        fx.push(toast_err(
                            "Not a modifier",
                            format!("`{text}`: a chord is written Shift+W (modifiers Shift, Ctrl, Alt, Cmd)"),
                        ));
                        return;
                    }
                    if !chord.is_empty() && im::is_key(&key) {
                        self.run_input(
                            InputCmd::AddBinding {
                                action,
                                binding: Binding::Chord {
                                    mods: chord,
                                    key: im::key_spelling(&key),
                                },
                            },
                            fx,
                        );
                        return;
                    }
                    if !im::is_key(&key) {
                        fx.push(toast_err(
                            "Not a key",
                            format!("`{key}` is not a key name (Space, KeyW or W, ArrowUp, Enter, F5, ShiftLeft, Digit1 ...)"),
                        ));
                        return;
                    }
                    self.run_input(
                        InputCmd::AddBinding {
                            action,
                            binding: Binding::Key(im::key_spelling(&key)),
                        },
                        fx,
                    );
                }
            }
            InputCmd::RemoveBinding { action, index } => {
                self.edit_input(&format!("Unbind {action}"), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    let mut bs = m.actions[i].bindings.clone();
                    if index >= bs.len() {
                        return Err("no such binding".into());
                    }
                    bs.remove(index);
                    im::set_bindings(t, i, &bs)
                });
            }
            InputCmd::SlotAdd {
                action,
                index,
                slot,
                key,
            } => {
                self.edit_input(&format!("Key of {action}"), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    if !im::is_key(&key) {
                        return Err(format!("`{key}` is not a key"));
                    }
                    let mut bs = m.actions[i].bindings.clone();
                    let list = bs
                        .get_mut(index)
                        .and_then(|b| slot_mut(b, &slot))
                        .ok_or("no such slot")?;
                    let spelled = im::key_spelling(&key);
                    if list.iter().any(|k| im::key_id(k) == im::key_id(&key)) {
                        return Err(format!("{} is already there.", im::key_label(&key)));
                    }
                    list.push(spelled);
                    im::set_bindings(t, i, &bs)
                });
            }
            InputCmd::SlotRemove {
                action,
                index,
                slot,
                key,
            } => {
                self.edit_input(&format!("Key of {action}"), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    let mut bs = m.actions[i].bindings.clone();
                    let list = bs
                        .get_mut(index)
                        .and_then(|b| slot_mut(b, &slot))
                        .ok_or("no such slot")?;
                    list.retain(|k| *k != key);
                    im::set_bindings(t, i, &bs)
                });
            }
            InputCmd::SetDeadzone { action, value } => {
                // a scrub of the field is one step; the view is not rebuilt under the pointer
                let Some(rel) = self.input_doc() else { return };
                let Some(s) = &mut self.session else { return };
                let Some(doc) = s.docs_mut().get_mut(&rel) else {
                    return;
                };
                let text = doc.text().to_string();
                let r = InputMap::read(&text).and_then(|m| {
                    let i = m.find(&action).ok_or("no such action".to_string())?;
                    im::set_deadzone(&text, i, value)
                });
                match r {
                    Ok(new) => {
                        let res = doc.gesture_scope(
                            &format!("input:deadzone:{action}"),
                            &format!("Dead zone of {action}"),
                            |d| d.replace_text(&new, "Dead zone"),
                        );
                        match res {
                            Ok(()) => self.revs.bar += 1,
                            Err(e) => fx.push(toast_err("Could not change", e.to_string())),
                        }
                    }
                    Err(e) => fx.push(toast_err("Could not change the dead zone", e)),
                }
            }
            InputCmd::SetContextFromField => {
                if let Some(action) = self.input.sel.clone() {
                    let context = self.input.context_text.trim().to_string();
                    self.run_input(InputCmd::SetContext { action, context }, fx);
                }
            }
            InputCmd::SetContext { action, context } => {
                self.input.context_text = context.clone();
                let what = if context.is_empty() {
                    format!("Take {action} out of its context")
                } else {
                    format!("Put {action} in the {context} context")
                };
                self.edit_input(&what, fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    im::set_context(t, i, &context)
                });
            }
            InputCmd::ToggleContext(c) => {
                if !self.input.collapsed.remove(&c) {
                    self.input.collapsed.insert(c);
                }
                self.input.rev += 1;
                self.revs.doc += 1;
            }
            InputCmd::AddContextFromField => {
                let name = self.input.ctx_new.trim().to_string();
                self.run_input(InputCmd::AddContext(name), fx);
            }
            InputCmd::AddContext(name) => {
                let name = name.trim().to_string();
                let used = self.input_map().and_then(Result::ok).is_some_and(|m| {
                    im::groups(&m, &self.input.extra_contexts)
                        .iter()
                        .any(|(c, _)| *c == name)
                });
                let bad = name.is_empty()
                    || name
                        .chars()
                        .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'));
                if bad {
                    fx.push(toast_err(
                        "Not a context name",
                        "Use letters, digits, `_` and `-`.",
                    ));
                } else if used {
                    fx.push(toast_err(
                        "Could not add the context",
                        format!("`{name}` is already a context of this map"),
                    ));
                } else {
                    self.input.extra_contexts.push(name);
                    self.input.ctx_new.clear();
                    self.input.rev += 1;
                    self.revs.doc += 1;
                }
            }
            InputCmd::RenameContextStart(c) => {
                self.input.ctx_rename_text = c.clone().unwrap_or_default();
                self.input.ctx_rename = c;
                self.input.rev += 1;
                self.revs.doc += 1;
            }
            InputCmd::RenameContextFromField => {
                if let Some(from) = self.input.ctx_rename.clone() {
                    let to = self.input.ctx_rename_text.trim().to_string();
                    self.run_input(InputCmd::RenameContext { from, to }, fx);
                }
            }
            InputCmd::RenameContext { from, to } => {
                let to = to.trim().to_string();
                // a context nobody is in yet is only a name in the tab
                let in_file = self
                    .input_map()
                    .and_then(Result::ok)
                    .is_some_and(|m| m.actions.iter().any(|a| a.context == from));
                let ok = if in_file {
                    let (f, t) = (from.clone(), to.clone());
                    self.edit_input(
                        &format!("Rename the {from} context to {to}"),
                        fx,
                        |text, m| im::rename_context(text, m, &f, &t),
                    )
                } else if to.is_empty()
                    || self.input.extra_contexts.contains(&to)
                    || self
                        .input_map()
                        .and_then(Result::ok)
                        .is_some_and(|m| m.actions.iter().any(|a| a.context == to))
                {
                    fx.push(toast_err(
                        "Could not rename the context",
                        format!("`{to}` is empty or already a context"),
                    ));
                    false
                } else {
                    for c in &mut self.input.extra_contexts {
                        if *c == from {
                            c.clone_from(&to);
                        }
                    }
                    true
                };
                if ok {
                    if self.input.collapsed.remove(&from) {
                        self.input.collapsed.insert(to.clone());
                    }
                    if self.input.context_text == from {
                        self.input.context_text = to;
                    }
                    self.input.ctx_rename = None;
                    self.input.rev += 1;
                    self.revs.doc += 1;
                }
            }
            InputCmd::SetInvert { action, on } => {
                self.edit_input(&format!("Invert {action}"), fx, |t, m| {
                    let i = m.find(&action).ok_or("no such action")?;
                    im::set_invert(t, i, on)
                });
            }
            InputCmd::Listen(l) => {
                self.input.listen = l;
                self.input.listen_frame = 0;
                self.input.rev += 1;
                self.revs.doc += 1;
            }
        }
    }

    /// Renames an action in the map and, through the generated `Action` enum, in the scripts that
    /// say `Action::Old`: one undo step across the map and the scripts. A script that cannot be
    /// changed is listed in a warning instead.
    fn rename_action(&mut self, from: &str, to: &str, fx: &mut Vec<Effect>) {
        if from == to {
            return;
        }
        let Some(rel) = self.input_doc() else { return };
        let map = match self.input_map() {
            Some(Ok(m)) => m,
            _ => return,
        };
        let Some(idx) = map.find(from) else { return };
        if let Err(e) = im::check_name(&map, to, Some(idx)) {
            fx.push(toast_err("Could not rename", e));
            return;
        }
        let (old_v, new_v) = (im::variant_name(from), im::variant_name(to));
        // the scripts that say `Action::Old` (opening one must not leave it the active tab)
        let was = self
            .session
            .as_ref()
            .and_then(|s| s.docs().active().map(str::to_string));
        let mut edits: Vec<(String, String, usize)> = Vec::new();
        let mut cannot: Vec<String> = Vec::new();
        if old_v != new_v {
            for (srel, text) in self.script_texts() {
                let (new, n) = im::rename_in_script(&text, &old_v, &new_v);
                if n == 0 {
                    continue;
                }
                let writable = self.session.as_mut().is_some_and(|s| {
                    (s.docs().get(&srel).is_some() || s.docs_mut().open(&srel).is_ok())
                        && s.docs().get(&srel).is_some_and(|d| d.read_only().is_none())
                });
                if writable {
                    edits.push((srel, new, n));
                } else {
                    cannot.push(srel);
                }
            }
        }
        if let (Some(was), Some(s)) = (&was, self.session.as_mut()) {
            s.docs_mut().activate(was);
        }
        // the usages that stay, for the warning
        let stay: Vec<Usage> = if cannot.is_empty() {
            vec![]
        } else {
            self.input_usages(from)
                .into_iter()
                .filter(|u| cannot.contains(&u.rel))
                .collect()
        };
        let Some(s) = &mut self.session else { return };
        let mut rels: Vec<&str> = vec![rel.as_str()];
        rels.extend(edits.iter().map(|(r, _, _)| r.as_str()));
        let label = format!("Rename action {from} to {to}");
        let r = s
            .docs_mut()
            .linked_group::<(), DocumentError>(&label, &rels, |docs| {
                let doc = docs
                    .get_mut(&rel)
                    .ok_or_else(|| DocumentError::NotOpen(rel.clone()))?;
                let new = im::rename(doc.text(), idx, to).map_err(|e| DocumentError::ReadOnly {
                    rel: rel.clone(),
                    reason: e,
                })?;
                doc.replace_text(&new, &label)?;
                for (srel, text, _) in &edits {
                    let d = docs
                        .get_mut(srel)
                        .ok_or_else(|| DocumentError::NotOpen(srel.clone()))?;
                    d.replace_text(text, &label)?;
                }
                Ok(())
            });
        match r {
            Ok(()) => {
                let n: usize = edits.iter().map(|(_, _, n)| n).sum();
                self.input.linked_scripts = edits.iter().map(|(r, _, _)| r.clone()).collect();
                if self.input.sel.as_deref() == Some(from) {
                    self.input.sel = Some(to.to_string());
                    self.input.rename_text = to.to_string();
                }
                if cannot.is_empty() {
                    self.input.warn = None;
                    self.input.usages.clear();
                    fx.push(toast_ok(
                        "Renamed",
                        if n == 0 {
                            format!("{from} is now {to}; no script used it")
                        } else {
                            format!(
                                "{from} is now {to}: {n} use{} in {} script{} follow{} (Cmd+S saves them with the map)",
                                if n == 1 { "" } else { "s" },
                                edits.len(),
                                if edits.len() == 1 { "" } else { "s" },
                                if edits.len() == 1 { "s" } else { "" },
                            )
                        },
                    ));
                } else {
                    self.input.warn = Some(format!(
                        "Renamed, but {} script{} could not be changed: these still say `Action::{old_v}`:",
                        cannot.len(),
                        if cannot.len() == 1 { "" } else { "s" }
                    ));
                    self.input.usages = stay;
                }
                self.input_changed();
            }
            Err(e) => fx.push(toast_err("Could not rename", e.to_string())),
        }
    }

    /// Cmd+S on an input map also saves the scripts its rename changed.
    pub(crate) fn save_input_links(&mut self, rel: &str, fx: &mut Vec<Effect>) {
        if self.input_doc().as_deref() != Some(rel) || self.input.linked_scripts.is_empty() {
            return;
        }
        let rels = std::mem::take(&mut self.input.linked_scripts);
        for r in rels {
            self.save_one(&r, fx, false);
        }
    }
}

/// `StudioCommand` for the editor's own commands.
pub fn cmd(c: InputCmd) -> StudioCommand {
    StudioCommand::Input(c)
}
