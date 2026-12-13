//! What floats over the code editor and what asks the analysis worker: the completion list, hover,
//! signature help, quick fixes, the find bar, and the prompts (quick open, outline, go to line,
//! rename, references, project search). State is in [`Popup`]; the views are built again when it
//! changes ([`render_layer`], [`render_prompt`]).

use std::path::PathBuf;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::{FocusCause, FocusedInput, InputFocus};
use bevy::picking::cursor::EntityCursor;
use bevy::picking::events::PointerClick;
use bevy::text::{EditableText, TextCursorStyle, TextEdit};
use bevy::ui::ComputedNode;
use bevy::ui_widgets::TextInput;
use bevy::window::SystemCursorIcon;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use prism_studio_core::editor::{self, Lang, Outcome, Replace, Sel};
use prism_studio_core::highlight;
use prism_studio_core::script::{ScriptDiag, TokenClass};
use prism_studio_core::script_lsp::{
    Action, CompletionItem, FileEdits, ItemKind, Place, Signature, Symbol,
};

use super::keys::Cmd;
use super::*;
use crate::commands::StudioCommand;

// ---- state -----------------------------------------------------------------------------------

/// The completion list.
#[derive(Clone, Debug)]
pub struct Completion {
    /// The document.
    pub rel: String,
    /// What the worker offered.
    pub items: Vec<CompletionItem>,
    /// The items the typed prefix lets through: `(index, matched chars)`.
    pub shown: Vec<(usize, Vec<usize>)>,
    /// The selected row of `shown`.
    pub sel: usize,
    /// The document revision the items were asked for.
    pub rev: u64,
}

/// A tooltip: Markdown-ish text.
#[derive(Clone, Debug)]
pub struct Tip {
    /// The document.
    pub rel: String,
    /// The text.
    pub text: String,
    /// The byte offset it is about.
    pub at: usize,
    /// It is a diagnostic's message.
    pub diag: bool,
}

/// The signature of the call being typed.
#[derive(Clone, Debug)]
pub struct SigHelp {
    /// The document.
    pub rel: String,
    /// The signature.
    pub sig: Signature,
}

/// The quick fix menu.
#[derive(Clone, Debug)]
pub struct Menu {
    /// The document.
    pub rel: String,
    /// The actions.
    pub actions: Vec<Action>,
    /// The selected one.
    pub sel: usize,
}

/// What a prompt is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptKind {
    /// Go to line.
    Goto,
    /// Open a file.
    QuickOpen,
    /// The symbols of the file.
    Outline,
    /// Rename the name at `offset`.
    Rename {
        /// Byte offset of the name.
        offset: usize,
    },
    /// Search the project.
    Project,
    /// The places that use a name.
    References,
}

/// What choosing an item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PAction {
    /// Go to a place of a file (1-based).
    Goto {
        /// The file.
        rel: String,
        /// Line.
        line: usize,
        /// Column.
        col: usize,
    },
    /// Open a file.
    Open(String),
}

/// A row of a prompt's list.
#[derive(Clone, Debug)]
pub struct PItem {
    /// The main text.
    pub label: String,
    /// The text after it.
    pub detail: String,
    /// What it does.
    pub action: PAction,
}

/// A prompt: a small panel over the editor with an input and a list.
#[derive(Clone, Debug)]
pub struct Prompt {
    /// What it is.
    pub kind: PromptKind,
    /// The editor it belongs to.
    pub rel: String,
    /// The input's text.
    pub query: String,
    /// Every row.
    pub items: Vec<PItem>,
    /// The rows the query lets through, best first, with the matched chars.
    pub shown: Vec<(usize, Vec<usize>)>,
    /// The selected row of `shown`.
    pub sel: usize,
    /// A line under the input.
    pub note: String,
    /// It has an input.
    pub input: bool,
    /// Bumped when what the list shows changes.
    pub rev: u64,
    /// The panel and the input, once built.
    pub root: Option<Entity>,
    /// The list's container.
    pub list: Option<Entity>,
    /// `rev` of the list as built.
    pub built: u64,
    /// Waiting for the worker: the document revision it was asked at.
    pub waiting: Option<u64>,
}

/// A key a prompt's input took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PKey {
    /// Up.
    Up,
    /// Down.
    Down,
    /// Enter.
    Enter,
    /// Esc.
    Esc,
    /// Shift+Enter in a find field.
    BackEnter,
    /// Cmd+Alt+Enter in a replace field.
    AllEnter,
}

/// Where the project search's answer comes from.
pub type SearchAnswer =
    std::sync::Mutex<std::sync::mpsc::Receiver<Result<Vec<editor::Hit>, String>>>;

/// Which find field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// What to find.
    Query,
    /// What to put.
    Replace,
}

/// A find field.
#[derive(Component, Clone, Debug)]
pub struct FindField {
    /// The document.
    pub rel: String,
    /// Which.
    pub which: Which,
}

/// The find bar.
#[derive(Component, Clone, Debug)]
pub struct FindBar {
    /// The document.
    pub rel: String,
}

/// The replace row of the find bar.
#[derive(Component, Clone, Debug)]
pub struct ReplaceRow {
    /// The document.
    pub rel: String,
}

/// The buttons of the find bar (rebuilt when its state changes).
#[derive(Component, Clone, Debug)]
pub struct FindButtons {
    /// The document.
    pub rel: String,
    /// The replace row's.
    pub replace: bool,
}

/// What a find button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindAct {
    /// Toggle regular expression.
    Regex,
    /// Toggle case sensitivity.
    Case,
    /// Toggle whole words.
    Word,
    /// Next match.
    Next,
    /// Previous match.
    Prev,
    /// Close the bar.
    Close,
    /// Open or close the replace row.
    Toggle,
    /// Replace the current match.
    Replace,
    /// Replace every match.
    ReplaceAll,
}

/// A button of the find bar.
#[derive(Component, Clone, Debug)]
pub struct FindButton {
    /// The document.
    pub rel: String,
    /// What it does.
    pub act: FindAct,
}

/// A row of a prompt's list.
#[derive(Component, Clone, Copy, Debug)]
pub struct PromptRow(pub usize);

/// The input of a prompt.
#[derive(Component, Clone, Copy, Debug)]
pub struct PromptInput;

/// A row of the completion list or the quick fix menu (a click chooses it).
#[derive(Component, Clone, Copy, Debug)]
pub struct ListRow {
    /// `true`: the menu; else the completion list.
    pub menu: bool,
    /// The index.
    pub index: usize,
}

/// The layer the completion, hover, signature and menu are built into.
#[derive(Component, Clone, Debug)]
pub struct PopupLayer {
    /// The document.
    pub rel: String,
}

/// Everything that floats and everything that waits for the worker.
#[derive(Resource, Default)]
pub struct Popup {
    /// The completion list.
    pub completion: Option<Completion>,
    /// The tooltip.
    pub tip: Option<Tip>,
    /// The signature help.
    pub sig: Option<SigHelp>,
    /// The quick fix menu.
    pub menu: Option<Menu>,
    /// The prompt.
    pub prompt: Option<Prompt>,
    /// The keys the prompt's input took.
    pub pkeys: Vec<PKey>,
    /// The keys a find field took.
    pub fkeys: Vec<(Which, PKey)>,
    /// A button of the find bar was pressed.
    pub fclicks: Vec<(String, FindAct)>,
    /// A row was clicked: `(menu, index)`.
    pub clicks: Vec<(bool, usize)>,
    /// A prompt row was clicked.
    pub row_clicks: Vec<usize>,
    /// The pointer rests here: `(document, position, offset, since, asked)`.
    pub dwell: Option<(String, Vec2, usize, Instant, bool)>,
    /// A completion was asked: `(document, offset, revision)`.
    pub want_complete: Option<(String, usize, u64)>,
    /// A signature was asked.
    pub want_sig: Option<(String, u64)>,
    /// A hover was asked.
    pub want_hover: Option<(String, usize)>,
    /// A references list was asked.
    pub want_refs: Option<(String, u64)>,
    /// A rename check was asked: `(document, offset)`.
    pub want_prepare: Option<(String, usize)>,
    /// Quick fixes were asked.
    pub want_actions: Option<(String, u64)>,
    /// An outline prompt waits for symbols.
    pub want_symbols: Option<String>,
    /// `Answers::count` last seen.
    pub seen: u64,
    /// What the layer was last built from.
    pub layer_key: u64,
    /// The text of the last rename: the worker is computing its edits.
    pub renaming: Option<(String, u64)>,
    /// The project search on its thread: what it was for and where its answer comes.
    pub search: Option<(u64, SearchAnswer)>,
}

static BLINKING: AtomicBool = AtomicBool::new(false);
static BLINK_THREAD: Once = Once::new();

/// Tells the blink thread whether an editor has the focus (the window then wakes twice a second,
/// to draw the caret on and off; otherwise it sleeps).
pub fn set_blinking(world: &mut World, on: bool) {
    BLINKING.store(on, Ordering::Relaxed);
    if on {
        BLINK_THREAD.call_once(|| {
            let wake = world.resource::<Studio>().wake.clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(530));
                    if BLINKING.load(Ordering::Relaxed) {
                        wake.wake();
                    }
                }
            });
        });
    }
}

/// Whether `wgsl-analyzer` is on `PATH` (it is not bridged: the built-in support is used either way).
pub fn wgsl_analyzer_on_path() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        std::env::var_os("PATH").is_some_and(|p| {
            std::env::split_paths(&p).any(|d| {
                let f = d.join("wgsl-analyzer");
                f.is_file() || d.join("wgsl-analyzer.exe").is_file()
            })
        })
    })
}

// ---- observers -------------------------------------------------------------------------------

fn on_field_key(
    mut ev: On<FocusedInput<KeyboardInput>>,
    prompts: Query<&PromptInput>,
    fields: Query<&FindField>,
    keys: Res<ButtonInput<Key>>,
    mut pop: ResMut<Popup>,
) {
    let t = ev.focused_entity;
    let is_prompt = prompts.get(t).is_ok();
    let field = fields.get(t).ok().map(|f| f.which);
    if !is_prompt && field.is_none() {
        return;
    }
    if ev.input.state != ButtonState::Pressed {
        return;
    }
    let shift = keys.pressed(Key::Shift);
    let cmd = keys.pressed(if cfg!(target_os = "macos") {
        Key::Super
    } else {
        Key::Control
    });
    let alt = keys.pressed(Key::Alt);
    let k = match ev.input.logical_key {
        Key::ArrowUp => PKey::Up,
        Key::ArrowDown => PKey::Down,
        Key::Enter if cmd && alt => PKey::AllEnter,
        Key::Enter if shift => PKey::BackEnter,
        Key::Enter => PKey::Enter,
        Key::Escape => PKey::Esc,
        _ => return,
    };
    ev.propagate(false);
    match field {
        Some(w) => pop.fkeys.push((w, k)),
        None => pop.pkeys.push(k),
    }
}

fn on_find_click(ev: On<PointerClick>, buttons: Query<&FindButton>, mut pop: ResMut<Popup>) {
    if let Ok(b) = buttons.get(ev.entity) {
        pop.fclicks.push((b.rel.clone(), b.act));
    }
}

fn on_row_click(
    ev: On<PointerClick>,
    rows: Query<&PromptRow>,
    list_rows: Query<&ListRow>,
    mut pop: ResMut<Popup>,
) {
    if let Ok(r) = rows.get(ev.entity) {
        pop.row_clicks.push(r.0);
    } else if let Ok(r) = list_rows.get(ev.entity) {
        pop.clicks.push((r.menu, r.index));
    }
}

/// Registers the observers of the fields and rows.
pub fn plugin(app: &mut App) {
    app.add_observer(on_field_key)
        .add_observer(on_find_click)
        .add_observer(on_row_click);
}

// ---- the worker ------------------------------------------------------------------------------

fn abs_of(world: &World, rel: &str) -> Option<PathBuf> {
    Some(world.resource::<Studio>().session()?.docs().abs_of(rel))
}

fn assets_of(world: &World) -> PathBuf {
    let studio = world.resource::<Studio>();
    studio
        .session()
        .map(|s| {
            s.project()
                .primary_root()
                .map_or_else(|| s.project().root().join("assets"), |r| r.path)
        })
        .unwrap_or_default()
}

fn with_rt<R>(
    world: &mut World,
    f: impl FnOnce(&mut crate::scripts::ScriptRuntime) -> R,
) -> Option<R> {
    let mut rt = world.get_non_send_mut::<crate::scripts::ScriptRuntime>()?;
    Some(f(&mut rt))
}

/// The project file the link under byte `at` names: a path as the assets name it (under the assets
/// folder), as the project names it, or beside the file.
pub fn link_target(world: &mut World, rel: &str, at: usize) -> Option<String> {
    let raw = {
        let st = state(world, rel)?;
        prism_studio_core::text_lang::link_at(&st.text, &st.tokens, at)?
    };
    let assets = assets_of(world);
    let studio = world.resource::<Studio>();
    let s = studio.session()?;
    let root = s.project().root();
    let mut candidates = Vec::new();
    if let Ok(a) = assets.strip_prefix(root) {
        candidates.push(format!("{}/{}", a.to_string_lossy(), raw));
    }
    candidates.push(raw.clone());
    if let Some((dir, _)) = rel.rsplit_once('/') {
        candidates.push(format!("{dir}/{raw}"));
    }
    candidates
        .into_iter()
        .map(|c| normalise(&c))
        .find(|c| s.files().iter().any(|f| f == c))
}

/// `a/b/../c` as `a/c`.
fn normalise(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            _ => out.push(p),
        }
    }
    out.join("/")
}

/// Asks for the outline of `rel` (a fresh analysis came in).
pub fn request_outline(world: &mut World, rel: &str, rev: u64) {
    let _ = rev;
    let lang = Lang::of(rel);
    if lang == Lang::Wesl {
        let Some(st) = state(world, rel) else { return };
        st.symbols = wesl_symbols(&st.text);
        return;
    }
    if lang != Lang::Gobo {
        return;
    }
    let Some(abs) = abs_of(world, rel) else {
        return;
    };
    with_rt(world, |rt| rt.request_symbols(abs));
    world.resource_mut::<Popup>().want_symbols = Some(rel.to_string());
}

/// The top-level declarations of a WESL/WGSL text, as an outline.
pub fn wesl_symbols(text: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut off = 0;
    for (i, line) in text.split('\n').enumerate() {
        let t = line.trim_start();
        let mut rest = t;
        // skip attributes on the same line (`@fragment fn main`)
        while rest.starts_with('@') {
            rest = match rest.find(char::is_whitespace) {
                Some(p) => rest[p..].trim_start(),
                None => "",
            };
        }
        for kw in ["fn", "struct", "const", "var", "alias", "override"] {
            if let Some(after) = rest.strip_prefix(kw)
                && after.starts_with(char::is_whitespace)
                && line.len() == t.len()
            {
                let after = rest[kw.len()..].trim_start();
                let name: String = after.chars().take_while(|c| editor::is_word(*c)).collect();
                if !name.is_empty() {
                    let col = line.find(&name).unwrap_or(0);
                    out.push(Symbol {
                        name,
                        detail: kw.to_string(),
                        depth: 0,
                        offset: off + col,
                        line: i + 1,
                    });
                }
                break;
            }
        }
        off += line.len() + 1;
    }
    out
}

/// F12 / Cmd+click: where the name at `at` is declared.
pub fn goto_definition(world: &mut World, rel: &str, at: usize) {
    // a path in a RON string or a Markdown link opens its file
    if let Some(target) = link_target(world, rel, at) {
        world.write_message(StudioCommand::OpenDocument {
            rel: target,
            line: None,
        });
        return;
    }
    let Some(abs) = abs_of(world, rel) else {
        return;
    };
    if Lang::of(rel) != Lang::Gobo {
        return;
    }
    with_rt(world, |rt| rt.request_definition(abs, at));
}

// ---- after an edit ---------------------------------------------------------------------------

/// Called after an edit changed the text: opens, refilters or closes the completion list, asks for
/// signature help, and closes what the edit made stale.
pub fn after_edit(world: &mut World, rel: &str, typed: Option<&str>) {
    let lang = Lang::of(rel);
    world.resource_mut::<Popup>().tip = None;
    world.resource_mut::<Popup>().dwell = None;
    if !lang.is_code() {
        return;
    }
    let Some(st) = state(world, rel) else { return };
    let (caret, rev) = (st.primary().head, st.rev);
    let before = st.text[..caret].chars().next_back();
    let before2 = st.text[..caret].chars().rev().nth(1);
    let single = typed.filter(|t| t.chars().count() == 1);
    let c = single.and_then(|s| s.chars().next());
    // signature help
    match c {
        Some('(') | Some(',') => {
            world.resource_mut::<Popup>().want_sig = Some((rel.to_string(), rev));
            if let Some(abs) = abs_of(world, rel) {
                with_rt(world, |rt| rt.request_signature(abs, caret));
            }
        }
        Some(')') => world.resource_mut::<Popup>().sig = None,
        _ => {
            if world.resource::<Popup>().sig.is_some()
                && let Some(abs) = abs_of(world, rel)
            {
                world.resource_mut::<Popup>().want_sig = Some((rel.to_string(), rev));
                with_rt(world, |rt| rt.request_signature(abs, caret));
            }
        }
    }
    // completion
    let word_char = c.is_some_and(editor::is_word);
    let trigger = word_char
        || c == Some('.')
        || (c == Some(':') && before2 == Some(':'))
        || (c == Some('@') && lang == Lang::Gobo);
    let open = world.resource::<Popup>().completion.is_some();
    if trigger || (open && typed.is_none() && before.is_some_and(editor::is_word)) {
        request_complete(world, rel);
    } else if open {
        // the typed char is not part of a name: the list goes away
        if typed.is_some() {
            world.resource_mut::<Popup>().completion = None;
        } else {
            refilter(world, rel);
        }
    }
}

fn request_complete(world: &mut World, rel: &str) {
    let Some(st) = state(world, rel) else { return };
    let (caret, rev) = (st.primary().head, st.rev);
    let lang = st.lang;
    let Some(abs) = abs_of(world, rel) else {
        return;
    };
    if lang == Lang::Wesl {
        // answered here: the shader support is on the main thread's side of the channel too
        let assets = assets_of(world);
        let st = state(world, rel).expect("the state");
        // the shader's path as the materials name it: under the assets folder
        let shader_rel = abs
            .strip_prefix(&assets)
            .map_or_else(|_| rel.to_string(), |p| p.to_string_lossy().into_owned());
        let items = prism_studio_core::wesl_lang::complete(&st.text, caret, &assets, &shader_rel);
        set_completion(world, rel, items, rev);
        return;
    }
    let assets = assets_of(world);
    world.resource_mut::<Popup>().want_complete = Some((rel.to_string(), caret, rev));
    with_rt(world, |rt| rt.request_complete(abs, caret, assets));
}

fn set_completion(world: &mut World, rel: &str, items: Vec<CompletionItem>, rev: u64) {
    let had_sel = world.resource::<Popup>().completion.as_ref().map(|c| c.sel);
    let mut c = Completion {
        rel: rel.to_string(),
        items,
        shown: Vec::new(),
        sel: had_sel.unwrap_or(0),
        rev,
    };
    let prefix = prefix_of(world, rel, &c.items);
    c.shown = filter_items(&c.items, &prefix);
    c.sel = 0;
    world.resource_mut::<Popup>().completion = if c.shown.is_empty() { None } else { Some(c) };
}

/// The text between the start of what the items replace and the caret.
fn prefix_of(world: &mut World, rel: &str, items: &[CompletionItem]) -> String {
    let Some(st) = state(world, rel) else {
        return String::new();
    };
    let caret = st.primary().head;
    let start = items.first().map_or(caret, |i| i.replace.0).min(caret);
    st.text.get(start..caret).unwrap_or("").to_string()
}

fn filter_items(items: &[CompletionItem], prefix: &str) -> Vec<(usize, Vec<usize>)> {
    let mut v: Vec<(i32, usize, Vec<usize>)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| {
            if prefix.is_empty() {
                Some((0, i, Vec::new()))
            } else {
                editor::fuzzy(prefix, &it.label).map(|(s, p)| (s, i, p))
            }
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    v.into_iter().take(200).map(|(_, i, p)| (i, p)).collect()
}

fn refilter(world: &mut World, rel: &str) {
    let Some(mut c) = world.resource_mut::<Popup>().completion.take() else {
        return;
    };
    let prefix = prefix_of(world, rel, &c.items);
    // the caret left the word it was completing: close
    let in_word = state(world, rel).is_some_and(|st| {
        let caret = st.primary().head;
        let start = c.items.first().map_or(caret, |i| i.replace.0);
        caret >= start && !st.text[start..caret].contains(['\n', ' ', '(', ')', ',', ';'])
    });
    c.shown = filter_items(&c.items, &prefix);
    c.sel = c.sel.min(c.shown.len().saturating_sub(1));
    if in_word && !c.shown.is_empty() {
        world.resource_mut::<Popup>().completion = Some(c);
    }
}

fn accept_completion(world: &mut World, rel: &str) {
    let Some(c) = world.resource_mut::<Popup>().completion.take() else {
        return;
    };
    let Some(&(idx, _)) = c.shown.get(c.sel) else {
        return;
    };
    let item = c.items[idx].clone();
    let Some(st) = state(world, rel) else { return };
    let (text, caret, rev) = (st.text.clone(), st.primary().head, st.rev);
    let start = item.replace.0.min(caret);
    let end = item.replace.1.max(caret).min(text.len());
    let mut edits = vec![Replace {
        start,
        end,
        text: item.text.clone(),
    }];
    // the extra edits (a `use` line) are valid for the text the list was made for
    if rev == c.rev {
        for e in &item.extra {
            edits.push(Replace {
                start: e.start,
                end: e.end,
                text: e.text.clone(),
            });
        }
    }
    edits.sort_by_key(|e| e.start);
    let shift: isize = edits
        .iter()
        .filter(|e| e.start < start)
        .map(|e| e.text.len() as isize - (e.end - e.start) as isize)
        .sum();
    let new_text = editor::apply(&text, &edits);
    let at = (start as isize + shift) as usize + item.caret.unwrap_or(item.text.len());
    let at = at.min(new_text.len());
    let out = Outcome {
        text: new_text,
        sels: vec![Sel::caret(at)],
    };
    if super::commit(world, rel, out, Kind::Step("Complete")) {
        // an accepted function leaves its signature up
        if item.kind == ItemKind::Function && item.text.ends_with(')') || item.text.contains('(') {
            after_edit(world, rel, Some("("));
        }
    }
}

// ---- commands the popups take first ----------------------------------------------------------

/// A command that goes to the open popup before the editor. `true`: taken.
pub fn on_cmd(world: &mut World, rel: &str, cmd: &Cmd) -> bool {
    let (has_menu, has_completion) = {
        let p = world.resource::<Popup>();
        (p.menu.is_some(), p.completion.is_some())
    };
    // a list prompt without a field (references) is driven from the editor's keys
    if !has_menu
        && !has_completion
        && world
            .resource::<Popup>()
            .prompt
            .as_ref()
            .is_some_and(|p| !p.input)
    {
        let k = match cmd {
            Cmd::Move(editor::Motion::Up(_), false) => Some(PKey::Up),
            Cmd::Move(editor::Motion::Down(_), false) => Some(PKey::Down),
            Cmd::Enter | Cmd::Tab => Some(PKey::Enter),
            Cmd::Escape => Some(PKey::Esc),
            _ => None,
        };
        if let Some(k) = k {
            world.resource_mut::<Popup>().pkeys.push(k);
            return true;
        }
    }
    if has_menu {
        match cmd {
            Cmd::Move(editor::Motion::Up(_), false) => step_menu(world, -1),
            Cmd::Move(editor::Motion::Down(_), false) => step_menu(world, 1),
            Cmd::Enter | Cmd::Tab => choose_menu(world, rel),
            Cmd::Escape => world.resource_mut::<Popup>().menu = None,
            _ => {
                world.resource_mut::<Popup>().menu = None;
                return false;
            }
        }
        return true;
    }
    if has_completion {
        match cmd {
            Cmd::Move(editor::Motion::Up(_), false) => step_completion(world, -1),
            Cmd::Move(editor::Motion::Down(_), false) => step_completion(world, 1),
            Cmd::Enter | Cmd::Tab => accept_completion(world, rel),
            Cmd::Escape => world.resource_mut::<Popup>().completion = None,
            Cmd::Move(..) | Cmd::Page(..) => {
                world.resource_mut::<Popup>().completion = None;
                return false;
            }
            _ => return false,
        }
        return true;
    }
    false
}

fn step_completion(world: &mut World, d: isize) {
    if let Some(c) = world.resource_mut::<Popup>().completion.as_mut() {
        let n = c.shown.len() as isize;
        c.sel = (c.sel as isize + d).rem_euclid(n.max(1)) as usize;
    }
}

fn step_menu(world: &mut World, d: isize) {
    if let Some(m) = world.resource_mut::<Popup>().menu.as_mut() {
        let n = m.actions.len() as isize;
        m.sel = (m.sel as isize + d).rem_euclid(n.max(1)) as usize;
    }
}

fn choose_menu(world: &mut World, rel: &str) {
    let Some(m) = world.resource_mut::<Popup>().menu.take() else {
        return;
    };
    if let Some(a) = m.actions.get(m.sel) {
        let _ = apply_files(world, rel, &a.files, "Quick fix");
    }
}

/// Esc closes the topmost popup. `true`: something closed.
pub fn escape(world: &mut World, rel: &str) -> bool {
    let mut p = world.resource_mut::<Popup>();
    if p.tip.is_some() || p.sig.is_some() {
        p.tip = None;
        p.sig = None;
        return true;
    }
    if let Some(st) = state(world, rel)
        && st.find.open
    {
        st.find.open = false;
        return true;
    }
    false
}

/// Closes what a click dismisses.
pub fn close_transient(world: &mut World) {
    let mut p = world.resource_mut::<Popup>();
    p.completion = None;
    p.tip = None;
    p.menu = None;
    p.dwell = None;
}

/// The mouse rests over a place: a tooltip is wanted after a pause.
pub fn hover(world: &mut World, rel: &str, local: Vec2) {
    let Some(st) = state(world, rel) else { return };
    let at = st.offset_at_px(local + st.scroll);
    // the same word as the tooltip shown
    let tip = world.resource::<Popup>().tip.clone();
    if let Some(t) = &tip
        && t.rel == rel
    {
        let same = state(world, rel).is_some_and(|st| {
            editor::word_range(&st.text, t.at).is_some_and(|r| r.contains(&at) || r.end == at)
                || t.at == at
        });
        if same {
            return;
        }
    }
    let mut p = world.resource_mut::<Popup>();
    p.tip = None;
    p.dwell = Some((rel.to_string(), local, at, Instant::now(), false));
}

/// The mouse left the view.
pub fn hover_out(world: &mut World) {
    let mut p = world.resource_mut::<Popup>();
    p.tip = None;
    p.dwell = None;
}

/// Commands that open something (the rest of the editor's commands are in `code::run`).
pub fn run(world: &mut World, rel: &str, cmd: Cmd) {
    match cmd {
        Cmd::Find(replace) => open_find(world, rel, replace),
        Cmd::FindNext(fwd) => find_step(world, rel, fwd),
        Cmd::QuickOpen => open_quick_open(world, rel),
        Cmd::Outline => open_outline(world, rel),
        Cmd::GotoLine => open_goto(world, rel),
        Cmd::ProjectSearch => open_project(world, rel),
        Cmd::Definition => {
            if let Some(at) = caret(world, rel) {
                goto_definition(world, rel, at);
            }
        }
        Cmd::References => {
            if let Some(at) = caret(world, rel)
                && let Some(abs) = abs_of(world, rel)
            {
                let rev = state(world, rel).map_or(0, |s| s.rev);
                world.resource_mut::<Popup>().want_refs = Some((rel.to_string(), rev));
                with_rt(world, |rt| rt.request_references(abs, at));
            }
        }
        Cmd::Rename => {
            if let Some(at) = caret(world, rel)
                && let Some(abs) = abs_of(world, rel)
            {
                world.resource_mut::<Popup>().want_prepare = Some((rel.to_string(), at));
                with_rt(world, |rt| rt.request_prepare_rename(abs, at));
            }
        }
        Cmd::Complete => request_complete(world, rel),
        Cmd::Signature => {
            if let Some(at) = caret(world, rel)
                && let Some(abs) = abs_of(world, rel)
            {
                let rev = state(world, rel).map_or(0, |s| s.rev);
                world.resource_mut::<Popup>().want_sig = Some((rel.to_string(), rev));
                with_rt(world, |rt| rt.request_signature(abs, at));
            }
        }
        Cmd::Actions => {
            let Some(st) = state(world, rel) else { return };
            let (s, e, rev) = (st.primary().start(), st.primary().end(), st.rev);
            if let Some(abs) = abs_of(world, rel) {
                world.resource_mut::<Popup>().want_actions = Some((rel.to_string(), rev));
                with_rt(world, |rt| rt.request_actions(abs, s, e));
            }
        }
        _ => {}
    }
}

// ---- the frame: answers, dwell, find, prompts ------------------------------------------------

/// Every frame, after the input: takes the worker's answers, runs the dwell timer, the find state
/// and the prompts, and builds what floats.
pub fn tick(world: &mut World) {
    answers(world);
    dwell(world);
    let mut q = world.query::<&CodeRoot>();
    let rels: Vec<String> = q.iter(world).map(|r| r.rel.clone()).collect();
    for rel in &rels {
        find_tick(world, rel);
    }
    prompt_tick(world);
    if let Some(rel) = rels.first() {
        render_layer(world, rel);
    }
}

fn answers(world: &mut World) {
    let count = with_rt(world, |rt| rt.answers.count).unwrap_or(0);
    if count == world.resource::<Popup>().seen {
        return;
    }
    world.resource_mut::<Popup>().seen = count;
    // completion
    let completion = with_rt(world, |rt| rt.answers.completion.take()).flatten();
    if let Some((file, offset, items)) = completion {
        let want = world.resource::<Popup>().want_complete.clone();
        if let Some((rel, at, rev)) = want
            && abs_of(world, &rel).as_deref() == Some(file.as_path())
            && at == offset
        {
            let now = state(world, &rel).map(|s| (s.primary().head, s.rev));
            // an answer for a text that moved on is dropped: a newer request is on its way
            if now == Some((at, rev)) {
                set_completion(world, &rel, items, rev);
            }
        }
    }
    // signature
    let sig = with_rt(world, |rt| rt.answers.signature.take()).flatten();
    if let Some(sig) = sig {
        let want = world.resource::<Popup>().want_sig.clone();
        if let Some((rel, _)) = want {
            world.resource_mut::<Popup>().sig = sig.map(|sig| SigHelp { rel, sig });
        }
    }
    // references
    let refs = with_rt(world, |rt| rt.answers.references.take()).flatten();
    if let Some(places) = refs {
        let want = world.resource_mut::<Popup>().want_refs.take();
        if let Some((rel, _)) = want {
            open_references(world, &rel, places);
        }
    }
    // prepare rename
    let prep = with_rt(world, |rt| rt.answers.prepare.take()).flatten();
    if let Some(r) = prep {
        let want = world.resource_mut::<Popup>().want_prepare.take();
        if let Some((rel, offset)) = want {
            match r {
                Ok((_, _, name)) => open_rename(world, &rel, offset, &name),
                Err(why) => open_note(world, &rel, "Rename", &why),
            }
        }
    }
    // rename
    let rn = with_rt(world, |rt| rt.answers.rename.take()).flatten();
    if let Some(r) = rn {
        let waiting = world.resource_mut::<Popup>().renaming.take();
        if let Some((rel, rev)) = waiting {
            let current = state(world, &rel).map(|s| s.rev);
            match r {
                Ok(files) if current == Some(rev) => {
                    close_prompt(world);
                    if let Err(e) = apply_files(world, &rel, &files, "Rename") {
                        open_note(world, &rel, "Rename", &e);
                    }
                }
                Ok(_) => open_note(
                    world,
                    &rel,
                    "Rename",
                    "The text changed meanwhile; try again.",
                ),
                Err(why) => {
                    if let Some(p) = world.resource_mut::<Popup>().prompt.as_mut() {
                        p.note = why;
                        p.rev += 1;
                    }
                }
            }
        }
    }
    // outline
    let syms = with_rt(world, |rt| rt.answers.symbols.take()).flatten();
    if let Some((file, symbols)) = syms {
        let want = world.resource::<Popup>().want_symbols.clone();
        if let Some(rel) = want
            && abs_of(world, &rel).as_deref() == Some(file.as_path())
            && let Some(st) = state(world, &rel)
        {
            st.symbols = symbols;
        }
        refresh_outline_prompt(world);
    }
    // quick fixes
    let acts = with_rt(world, |rt| rt.answers.actions.take()).flatten();
    if let Some(actions) = acts {
        let want = world.resource_mut::<Popup>().want_actions.take();
        if let Some((rel, _)) = want {
            world.resource_mut::<Popup>().menu = if actions.is_empty() {
                None
            } else {
                Some(Menu {
                    rel,
                    actions,
                    sel: 0,
                })
            };
        }
    }
    // hover
    let hover_text = with_rt(world, |rt| rt.hover.take()).flatten();
    if let Some(text) = hover_text {
        let want = world.resource_mut::<Popup>().want_hover.take();
        if let Some((rel, at)) = want {
            world.resource_mut::<Popup>().tip = Some(Tip {
                rel,
                text,
                at,
                diag: false,
            });
        }
    }
}

fn dwell(world: &mut World) {
    let Some((rel, _, at, since, asked)) = world.resource::<Popup>().dwell.clone() else {
        return;
    };
    if asked || since.elapsed() < Duration::from_millis(380) {
        // the window must wake once more to see the pause end
        if !asked {
            world.write_message(bevy::window::RequestRedraw);
        }
        return;
    }
    if let Some(d) = world.resource_mut::<Popup>().dwell.as_mut() {
        d.4 = true;
    }
    // a diagnostic under the pointer says its message first
    let diag = state(world, &rel).and_then(|st| {
        st.current
            .then(|| {
                st.diags
                    .iter()
                    .find(|d| at >= d.start && at <= d.end.max(d.start + 1))
                    .cloned()
            })
            .flatten()
    });
    if let Some(d) = diag {
        world.resource_mut::<Popup>().tip = Some(Tip {
            rel,
            text: format!("{}: {}", d.code, d.message),
            at,
            diag: true,
        });
        return;
    }
    if Lang::of(&rel) != Lang::Gobo {
        return;
    }
    let on_word = state(world, &rel).is_some_and(|st| editor::word_range(&st.text, at).is_some());
    if on_word && let Some(abs) = abs_of(world, &rel) {
        world.resource_mut::<Popup>().want_hover = Some((rel, at));
        with_rt(world, |rt| rt.request_hover(abs, at));
    }
}

// ---- rename and quick-fix edits --------------------------------------------------------------

/// Applies edits to files: an open document is changed as one step, a file that is not open is
/// opened first. Every file is one undo step of its own document.
fn apply_files(
    world: &mut World,
    rel: &str,
    files: &[FileEdits],
    label: &'static str,
) -> Result<(), String> {
    let root = world
        .resource::<Studio>()
        .session()
        .map(|s| s.project().root().to_path_buf())
        .ok_or("no project")?;
    for f in files {
        let frel = f
            .file
            .strip_prefix(&root)
            .map_err(|_| "a file outside the project".to_string())?
            .to_string_lossy()
            .into_owned();
        let new = {
            let mut studio = world.resource_mut::<Studio>();
            let s = studio.session.as_mut().ok_or("no project")?;
            let key = s.docs_mut().open(&frel).map_err(|e| e.to_string())?;
            let doc = s.docs().get(&key).ok_or("the document is gone")?;
            let mut edits: Vec<Replace> = f
                .edits
                .iter()
                .map(|e| Replace {
                    start: e.start,
                    end: e.end,
                    text: e.text.clone(),
                })
                .collect();
            edits.sort_by_key(|e| e.start);
            let new = editor::apply(doc.text(), &edits);
            let doc = s.docs_mut().get_mut(&key).ok_or("the document is gone")?;
            doc.replace_text(&new, label).map_err(|e| e.to_string())?;
            studio.revs.bar += 1;
            new
        };
        let _ = new;
    }
    let _ = rel;
    Ok(())
}

// ---- find ------------------------------------------------------------------------------------

/// Builds the find bar into the root of the editor (hidden until it opens).
pub fn build_find_bar(c: &mut Commands, theme: &PrismTheme, root: Entity, rel: &str) {
    let bar = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                display: Display::None,
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                row_gap: Val::Px(4.0),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            FindBar {
                rel: rel.to_string(),
            },
            ui::tid("studio.script.find"),
            ChildOf(root),
        ))
        .id();
    let row = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
            ChildOf(bar),
        ))
        .id();
    field(
        c,
        theme,
        row,
        rel,
        Which::Query,
        "Find",
        "studio.script.find.query",
    );
    c.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            ..default()
        },
        FindButtons {
            rel: rel.to_string(),
            replace: false,
        },
        ChildOf(row),
    ));
    let row2 = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                display: Display::None,
                ..default()
            },
            ReplaceRow {
                rel: rel.to_string(),
            },
            ChildOf(bar),
        ))
        .id();
    field(
        c,
        theme,
        row2,
        rel,
        Which::Replace,
        "Replace",
        "studio.script.find.replace",
    );
    c.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            ..default()
        },
        FindButtons {
            rel: rel.to_string(),
            replace: true,
        },
        ChildOf(row2),
    ));
}

fn field(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    rel: &str,
    which: Which,
    _hint: &str,
    id: &'static str,
) {
    c.spawn((
        Node {
            width: Val::Px(260.0),
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(theme.color(token::FIELD_BG_EDIT)),
        BorderColor::all(theme.color(token::FIELD_BORDER)),
        TextInput,
        EditableText {
            visible_lines: Some(1.0),
            ..EditableText::new("")
        },
        TabIndex(0),
        theme.text(TextRole::MonoSmall),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        TextCursorStyle {
            color: theme.color(token::ACCENT_GRAPH),
            selection_color: theme.color(token::SELECTION_FILL),
            unfocused_selection_color: Color::NONE,
            ..default()
        },
        EntityCursor::System(SystemCursorIcon::Text),
        FindField {
            rel: rel.to_string(),
            which,
        },
        ui::tid(id),
        ChildOf(parent),
    ));
}

fn find_opts(f: &super::Find) -> editor::FindOpts {
    editor::FindOpts {
        query: f.query.clone(),
        regex: f.regex,
        case: f.case,
        word: f.word,
    }
}

/// Cmd+F / Cmd+Opt+F.
fn open_find(world: &mut World, rel: &str, replace: bool) {
    let Some(st) = state(world, rel) else { return };
    // a one-line selection (or the word at the caret) is what to find
    let p = st.primary();
    let seed = if !p.is_empty() && !st.text[p.start()..p.end()].contains('\n') {
        Some(st.text[p.start()..p.end()].to_string())
    } else if st.find.query.is_empty() {
        editor::word_range(&st.text, p.head).map(|r| st.text[r].to_string())
    } else {
        None
    };
    st.find.open = true;
    st.find.replace = replace || st.find.replace && replace;
    st.find.focus = true;
    if let Some(q) = seed {
        st.find.query = q.clone();
        set_field(world, rel, Which::Query, &q);
    }
    close_transient(world);
}

pub(crate) fn set_find_text(world: &mut World, rel: &str, replace: bool, text: &str) {
    set_field(
        world,
        rel,
        if replace {
            Which::Replace
        } else {
            Which::Query
        },
        text,
    );
}

/// Puts `text` in the prompt's field, as typing would.
pub(crate) fn set_prompt_text(world: &mut World, text: &str) {
    let mut q = world.query_filtered::<Entity, With<PromptInput>>();
    if let Some(e) = q.iter(world).next()
        && let Some(mut t) = world.get_mut::<EditableText>(e)
    {
        t.editor_mut().set_text(text);
        t.queue_edit(TextEdit::TextEnd(false));
    }
}

fn set_field(world: &mut World, rel: &str, which: Which, text: &str) {
    let mut q = world.query::<(Entity, &FindField)>();
    let Some(e) = q
        .iter(world)
        .find(|(_, f)| f.rel == rel && f.which == which)
        .map(|(e, _)| e)
    else {
        return;
    };
    if let Some(mut t) = world.get_mut::<EditableText>(e) {
        t.editor_mut().set_text(text);
        t.queue_edit(TextEdit::TextEnd(false));
    }
}

fn field_text(world: &mut World, rel: &str, which: Which) -> Option<String> {
    let mut q = world.query::<(&FindField, &EditableText)>();
    q.iter(world)
        .find(|(f, _)| f.rel == rel && f.which == which)
        .map(|(_, t)| t.value().to_string())
}

fn find_tick(world: &mut World, rel: &str) {
    // the bar's visibility
    let (open, replace, focus) = {
        let Some(st) = state(world, rel) else { return };
        (st.find.open, st.find.replace, st.find.focus)
    };
    if let Some(bar) = first::<FindBar>(world, |b| b.rel == rel)
        && let Some(mut n) = world.get_mut::<Node>(bar)
    {
        let d = if open { Display::Flex } else { Display::None };
        if n.display != d {
            n.display = d;
        }
    }
    if let Some(row) = first::<ReplaceRow>(world, |b| b.rel == rel)
        && let Some(mut n) = world.get_mut::<Node>(row)
    {
        let d = if open && replace {
            Display::Flex
        } else {
            Display::None
        };
        if n.display != d {
            n.display = d;
        }
    }
    if !open {
        return;
    }
    if focus {
        let mut q = world.query::<(Entity, &FindField)>();
        // opening the bar (with or without the replace row) puts the caret in the query
        let which = Which::Query;
        if let Some(e) = q
            .iter(world)
            .find(|(_, f)| f.rel == rel && f.which == which)
            .map(|(e, _)| e)
        {
            if let Some(mut t) = world.get_mut::<EditableText>(e) {
                t.queue_edit(TextEdit::SelectAll);
            }
            world
                .resource_mut::<InputFocus>()
                .set(e, FocusCause::Navigated);
            if let Some(st) = state(world, rel) {
                st.find.focus = false;
            }
        }
    }
    // typing in the fields
    if let Some(q) = field_text(world, rel, Which::Query)
        && let Some(st) = state(world, rel)
        && st.find.query != q
    {
        st.find.query = q;
        st.find.cur = None;
        recompute_hits(world, rel, true);
    }
    if let Some(r) = field_text(world, rel, Which::Replace)
        && let Some(st) = state(world, rel)
    {
        st.find.repl = r;
    }
    // the keys of the fields
    let keys: Vec<(Which, PKey)> = std::mem::take(&mut world.resource_mut::<Popup>().fkeys);
    for (w, k) in keys {
        match (w, k) {
            (_, PKey::Esc) => close_find(world, rel),
            (Which::Query, PKey::Enter) | (_, PKey::Down) => find_step(world, rel, true),
            (Which::Query, PKey::BackEnter) | (_, PKey::Up) => find_step(world, rel, false),
            (Which::Replace, PKey::Enter) => replace_one(world, rel),
            (_, PKey::AllEnter) => replace_all(world, rel),
            _ => {}
        }
    }
    let clicks: Vec<(String, FindAct)> = std::mem::take(&mut world.resource_mut::<Popup>().fclicks);
    for (r, act) in clicks {
        if r != rel {
            continue;
        }
        match act {
            FindAct::Regex | FindAct::Case | FindAct::Word => {
                if let Some(st) = state(world, rel) {
                    match act {
                        FindAct::Regex => st.find.regex = !st.find.regex,
                        FindAct::Case => st.find.case = !st.find.case,
                        _ => st.find.word = !st.find.word,
                    }
                }
                recompute_hits(world, rel, true);
            }
            FindAct::Next => find_step(world, rel, true),
            FindAct::Prev => find_step(world, rel, false),
            FindAct::Close => close_find(world, rel),
            FindAct::Toggle => {
                if let Some(st) = state(world, rel) {
                    st.find.replace = !st.find.replace;
                }
            }
            FindAct::Replace => replace_one(world, rel),
            FindAct::ReplaceAll => replace_all(world, rel),
        }
    }
    // the hits follow the text
    recompute_hits(world, rel, false);
    buttons(world, rel);
}

fn first<C: Component>(world: &mut World, pick: impl Fn(&C) -> bool) -> Option<Entity> {
    let mut q = world.query::<(Entity, &C)>();
    q.iter(world).find(|(_, c)| pick(c)).map(|(e, _)| e)
}

fn close_find(world: &mut World, rel: &str) {
    if let Some(st) = state(world, rel) {
        st.find.open = false;
    }
    if let Some(v) = first::<CodeView>(world, |v| v.rel == rel) {
        world
            .resource_mut::<InputFocus>()
            .set(v, FocusCause::Navigated);
    }
}

/// Recomputes the hits when the text or the options changed (`select`: also moves to the nearest).
fn recompute_hits(world: &mut World, rel: &str, select: bool) {
    let Some(st) = state(world, rel) else { return };
    let flags = u8::from(st.find.regex) | u8::from(st.find.case) << 1 | u8::from(st.find.word) << 2;
    let key = (st.rev, st.find.query.clone(), flags);
    if st.find.key == key && !select {
        return;
    }
    st.find.key = key;
    match editor::find_all(&st.text, &find_opts(&st.find)) {
        Ok(h) => {
            st.find.hits = h;
            st.find.err = None;
        }
        Err(e) => {
            st.find.hits.clear();
            st.find.err = Some(e);
        }
    }
    if st.find.hits.is_empty() {
        st.find.cur = None;
        return;
    }
    let from = st.primary().start();
    let nearest = st
        .find
        .hits
        .iter()
        .position(|h| h.start >= from)
        .unwrap_or(0);
    if select || st.find.cur.is_none() {
        st.find.cur = Some(nearest.min(st.find.hits.len() - 1));
    } else if let Some(c) = st.find.cur {
        st.find.cur = Some(c.min(st.find.hits.len() - 1));
    }
    if select {
        select_hit(world, rel);
    }
}

fn select_hit(world: &mut World, rel: &str) {
    let Some(st) = state(world, rel) else { return };
    if let Some(c) = st.find.cur
        && let Some(h) = st.find.hits.get(c).cloned()
    {
        st.sels = vec![Sel::range(h.start, h.end)];
        st.reveal = true;
        st.moved = Instant::now();
        let l = st.line_of(h.start);
        st.reveal_line(l);
    }
}

fn find_step(world: &mut World, rel: &str, fwd: bool) {
    let Some(st) = state(world, rel) else { return };
    if !st.find.open && st.find.query.is_empty() {
        open_find(world, rel, false);
        return;
    }
    recompute_hits(world, rel, false);
    let Some(st) = state(world, rel) else { return };
    let n = st.find.hits.len();
    if n == 0 {
        return;
    }
    // from the caret: the next hit that starts after the selection, or before it
    let p = st.primary();
    let next = if fwd {
        st.find
            .hits
            .iter()
            .position(|h| h.start >= p.end() && !(h.start == p.start() && h.end == p.end()))
            .unwrap_or(0)
    } else {
        st.find
            .hits
            .iter()
            .rposition(|h| h.end <= p.start() && !(h.start == p.start() && h.end == p.end()))
            .unwrap_or(n - 1)
    };
    st.find.cur = Some(next);
    select_hit(world, rel);
}

fn replace_one(world: &mut World, rel: &str) {
    recompute_hits(world, rel, false);
    let Some(st) = state(world, rel) else { return };
    let Some(c) = st.find.cur else { return };
    let Some(h) = st.find.hits.get(c).cloned() else {
        return;
    };
    let opts = find_opts(&st.find);
    let text = st.text.clone();
    let repl = st.find.repl.clone();
    let Ok(rep) = editor::replacement(&text, &opts, h.clone(), &repl) else {
        return;
    };
    let new = editor::apply(
        &text,
        &[Replace {
            start: h.start,
            end: h.end,
            text: rep.clone(),
        }],
    );
    let at = h.start + rep.len();
    if super::commit(
        world,
        rel,
        Outcome {
            text: new,
            sels: vec![Sel::caret(at)],
        },
        Kind::Step("Replace"),
    ) {
        recompute_hits(world, rel, true);
    }
}

fn replace_all(world: &mut World, rel: &str) {
    let Some(st) = state(world, rel) else { return };
    let (text, opts, repl) = (st.text.clone(), find_opts(&st.find), st.find.repl.clone());
    let Ok((new, n)) = editor::replace_all(&text, &opts, &repl) else {
        return;
    };
    if n == 0 {
        return;
    }
    let at = st.primary().start().min(new.len());
    let at = (0..=at)
        .rev()
        .find(|i| new.is_char_boundary(*i))
        .unwrap_or(0);
    super::commit(
        world,
        rel,
        Outcome {
            text: new,
            sels: vec![Sel::caret(at)],
        },
        Kind::Step("Replace all"),
    );
    recompute_hits(world, rel, true);
}

/// The toggles, the count and the arrows of the find bar, built again when they change.
fn buttons(world: &mut World, rel: &str) {
    let Some(st) = state(world, rel) else { return };
    let f = st.find.clone();
    let key = (
        f.regex,
        f.case,
        f.word,
        f.hits.len(),
        f.cur,
        f.err.clone(),
        f.replace,
        f.query.is_empty(),
    );
    let mut q = world.query::<(Entity, &FindButtons)>();
    let containers: Vec<(Entity, bool)> = q
        .iter(world)
        .filter(|(_, b)| b.rel == rel)
        .map(|(e, b)| (e, b.replace))
        .collect();
    for (e, replace) in containers {
        let tag = render::Built(super::render_hash(&(key.clone(), replace)));
        if world.get::<render::Built>(e) == Some(&tag) {
            continue;
        }
        let kids: Vec<Entity> = world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        let (rel_s, f2) = (rel.to_string(), f.clone());
        ui::build(world, |c, theme| {
            if replace {
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    "Replace",
                    FindAct::Replace,
                    false,
                    "studio.script.find.replace1",
                );
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    "All",
                    FindAct::ReplaceAll,
                    false,
                    "studio.script.find.replaceall",
                );
            } else {
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    "Aa",
                    FindAct::Case,
                    f2.case,
                    "studio.script.find.case",
                );
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    "W",
                    FindAct::Word,
                    f2.word,
                    "studio.script.find.word",
                );
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    ".*",
                    FindAct::Regex,
                    f2.regex,
                    "studio.script.find.regex",
                );
                let count = match (&f2.err, f2.hits.len(), f2.cur) {
                    (Some(_), _, _) => "bad pattern".to_string(),
                    (None, 0, _) if f2.query.is_empty() => String::new(),
                    (None, 0, _) => "No results".to_string(),
                    (None, n, Some(c)) => format!("{} of {n}", c + 1),
                    (None, n, None) => format!("{n}"),
                };
                let l = ui::label(c, theme, e, TextRole::Small, token::TEXT_SECONDARY, count);
                c.entity(l).insert(ui::tid("studio.script.find.count"));
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    "\u{2191}",
                    FindAct::Prev,
                    false,
                    "studio.script.find.prev",
                );
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    "\u{2193}",
                    FindAct::Next,
                    false,
                    "studio.script.find.next",
                );
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    if f2.replace { "\u{2212}" } else { "+" },
                    FindAct::Toggle,
                    false,
                    "studio.script.find.toggle",
                );
                chip(
                    c,
                    theme,
                    e,
                    &rel_s,
                    "x",
                    FindAct::Close,
                    false,
                    "studio.script.find.close",
                );
            }
        });
        world.entity_mut(e).insert(tag);
    }
}

#[allow(clippy::too_many_arguments)]
fn chip(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    rel: &str,
    label: &str,
    act: FindAct,
    on: bool,
    id: &'static str,
) {
    let b = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(7.0), Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(if on {
                theme.color(token::ACCENT_GRAPH).with_alpha(0.3)
            } else {
                theme.color(token::SURFACE_FLOAT)
            }),
            BorderColor::all(if on {
                theme.color(token::ACCENT_GRAPH)
            } else {
                theme.color(token::BORDER_SUBTLE)
            }),
            FindButton {
                rel: rel.to_string(),
                act,
            },
            EntityCursor::System(SystemCursorIcon::Pointer),
            ui::tid(id),
            ChildOf(parent),
        ))
        .id();
    ui::label(
        c,
        theme,
        b,
        TextRole::Small,
        token::TEXT_PRIMARY,
        label.to_string(),
    );
}

// ---- prompts ---------------------------------------------------------------------------------

fn start_prompt(world: &mut World, p: Prompt) {
    close_prompt(world);
    close_transient(world);
    world.resource_mut::<Popup>().prompt = Some(p);
}

fn new_prompt(kind: PromptKind, rel: &str, input: bool) -> Prompt {
    Prompt {
        kind,
        rel: rel.to_string(),
        query: String::new(),
        items: Vec::new(),
        shown: Vec::new(),
        sel: 0,
        note: String::new(),
        input,
        rev: 1,
        root: None,
        list: None,
        built: 0,
        waiting: None,
    }
}

fn close_prompt(world: &mut World) {
    let p = world.resource_mut::<Popup>().prompt.take();
    if let Some(p) = p {
        if let Some(r) = p.root
            && let Ok(e) = world.get_entity_mut(r)
        {
            e.despawn();
        }
        // the focus goes back to the text
        if let Some(v) = first::<CodeView>(world, |v| v.rel == p.rel) {
            world
                .resource_mut::<InputFocus>()
                .set(v, FocusCause::Navigated);
        }
    }
}

fn open_goto(world: &mut World, rel: &str) {
    let lines = state(world, rel).map_or(1, |s| s.starts.len());
    let mut p = new_prompt(PromptKind::Goto, rel, true);
    p.note = format!("Type a line number between 1 and {lines}");
    start_prompt(world, p);
}

fn open_quick_open(world: &mut World, rel: &str) {
    let files: Vec<String> = world
        .resource::<Studio>()
        .session()
        .map(|s| s.files().iter().cloned().collect())
        .unwrap_or_default();
    let open: Vec<String> = world
        .resource::<Studio>()
        .session()
        .map(|s| s.docs().iter().map(|d| d.rel().to_string()).collect())
        .unwrap_or_default();
    let mut items: Vec<PItem> = Vec::new();
    for f in open
        .iter()
        .chain(files.iter().filter(|f| !open.contains(f)))
    {
        let (dir, name) = f.rsplit_once('/').map_or(("", f.as_str()), |(d, n)| (d, n));
        items.push(PItem {
            label: name.to_string(),
            detail: dir.to_string(),
            action: PAction::Open(f.clone()),
        });
    }
    let mut p = new_prompt(PromptKind::QuickOpen, rel, true);
    p.items = items;
    refilter_prompt(&mut p);
    start_prompt(world, p);
}

fn open_outline(world: &mut World, rel: &str) {
    let mut p = new_prompt(PromptKind::Outline, rel, true);
    p.items = outline_items(world, rel);
    refilter_prompt(&mut p);
    start_prompt(world, p);
    // fresh symbols come in a moment
    let rev = state(world, rel).map_or(0, |s| s.rev);
    request_outline(world, rel, rev);
}

fn outline_items(world: &mut World, rel: &str) -> Vec<PItem> {
    let Some(st) = state(world, rel) else {
        return Vec::new();
    };
    st.symbols
        .iter()
        .map(|s| PItem {
            label: format!("{}{}", "  ".repeat(s.depth), s.name),
            detail: s.detail.clone(),
            action: PAction::Goto {
                rel: rel.to_string(),
                line: s.line,
                col: editor::col_of(&st.text, s.offset) + 1,
            },
        })
        .collect()
}

fn refresh_outline_prompt(world: &mut World) {
    let rel = match world.resource::<Popup>().prompt.as_ref() {
        Some(p) if p.kind == PromptKind::Outline => p.rel.clone(),
        _ => return,
    };
    let items = outline_items(world, &rel);
    if let Some(p) = world.resource_mut::<Popup>().prompt.as_mut() {
        p.items = items;
        refilter_prompt(p);
    }
}

fn open_references(world: &mut World, rel: &str, places: Vec<Place>) {
    let root = world
        .resource::<Studio>()
        .session()
        .map(|s| s.project().root().to_path_buf())
        .unwrap_or_default();
    let mut p = new_prompt(PromptKind::References, rel, false);
    p.note = if places.is_empty() {
        "No references".to_string()
    } else {
        format!(
            "{} reference{}",
            places.len(),
            if places.len() == 1 { "" } else { "s" }
        )
    };
    for pl in places {
        let r = pl
            .file
            .strip_prefix(&root)
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|_| pl.file.to_string_lossy().into_owned());
        p.items.push(PItem {
            label: format!("{r}:{}:{}", pl.line, pl.col),
            detail: pl.preview,
            action: PAction::Goto {
                rel: r,
                line: pl.line,
                col: pl.col,
            },
        });
    }
    refilter_prompt(&mut p);
    start_prompt(world, p);
}

fn open_rename(world: &mut World, rel: &str, offset: usize, name: &str) {
    let mut p = new_prompt(PromptKind::Rename { offset }, rel, true);
    p.query = name.to_string();
    p.note = "Enter renames it everywhere; Esc cancels".to_string();
    start_prompt(world, p);
}

fn open_note(world: &mut World, rel: &str, title: &str, note: &str) {
    let mut p = new_prompt(PromptKind::References, rel, false);
    p.note = format!("{title}: {note}");
    start_prompt(world, p);
}

fn open_project(world: &mut World, rel: &str) {
    let mut p = new_prompt(PromptKind::Project, rel, true);
    p.note = "Type, then Enter to search the project".to_string();
    start_prompt(world, p);
}

/// Filters a prompt's rows by its query.
fn refilter_prompt(p: &mut Prompt) {
    match p.kind {
        PromptKind::QuickOpen | PromptKind::Outline => {
            let q = p.query.trim();
            let mut v: Vec<(i32, usize, Vec<usize>)> = p
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| {
                    if q.is_empty() {
                        return Some((0, i, Vec::new()));
                    }
                    // the path counts too, so `mat/rock` finds the file
                    let hay = if it.detail.is_empty() {
                        it.label.clone()
                    } else {
                        format!("{} {}", it.label.trim_start(), it.detail)
                    };
                    editor::fuzzy(q, &hay).map(|(s, pos)| {
                        let off = it.label.chars().count() - it.label.trim_start().chars().count();
                        let pos: Vec<usize> = pos
                            .into_iter()
                            .filter(|x| *x < it.label.trim_start().chars().count())
                            .map(|x| x + off)
                            .collect();
                        (s, i, pos)
                    })
                })
                .collect();
            if p.kind == PromptKind::QuickOpen {
                v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            }
            p.shown = v
                .into_iter()
                .take(200)
                .map(|(_, i, pos)| (i, pos))
                .collect();
        }
        _ => {
            p.shown = (0..p.items.len())
                .take(500)
                .map(|i| (i, Vec::new()))
                .collect();
        }
    }
    p.sel = p.sel.min(p.shown.len().saturating_sub(1));
    p.rev += 1;
}

fn prompt_tick(world: &mut World) {
    let Some(mut p) = world.resource_mut::<Popup>().prompt.take() else {
        return;
    };
    // build the panel the first time
    if p.root.is_none() {
        let rel = p.rel.clone();
        let Some(root) = first::<CodeRoot>(world, |r| r.rel == rel) else {
            world.resource_mut::<Popup>().prompt = Some(p);
            return;
        };
        let title = match &p.kind {
            PromptKind::Goto => "Go to line",
            PromptKind::QuickOpen => "Open file",
            PromptKind::Outline => "Go to symbol",
            PromptKind::Rename { .. } => "Rename symbol",
            PromptKind::Project => "Search in project",
            PromptKind::References => "References",
        };
        let (input, query) = (p.input, p.query.clone());
        let panel = ui::build(world, |c, theme| {
            let panel = c
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Px(30.0),
                        right: Val::Px(24.0),
                        width: Val::Px(520.0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(8.0)),
                        row_gap: Val::Px(6.0),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::SURFACE_FLOAT)),
                    BorderColor::all(theme.color(token::BORDER_DEFAULT)),
                    GlobalZIndex(60),
                    ui::tid("studio.script.prompt"),
                    ChildOf(root),
                ))
                .id();
            ui::label(
                c,
                theme,
                panel,
                TextRole::Small,
                token::TEXT_SECONDARY,
                title,
            );
            if input {
                c.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(3.0)),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::FIELD_BG_EDIT)),
                    BorderColor::all(theme.color(token::ACCENT_GRAPH)),
                    TextInput,
                    EditableText {
                        visible_lines: Some(1.0),
                        ..EditableText::new(&query)
                    },
                    TabIndex(0),
                    theme.text(TextRole::MonoSmall),
                    TextColor(theme.color(token::TEXT_PRIMARY)),
                    TextCursorStyle {
                        color: theme.color(token::ACCENT_GRAPH),
                        selection_color: theme.color(token::SELECTION_FILL),
                        unfocused_selection_color: Color::NONE,
                        ..default()
                    },
                    PromptInput,
                    ui::tid("studio.script.prompt.input"),
                    ChildOf(panel),
                ));
            }
            panel
        });
        let list = world
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                ui::tid("studio.script.prompt.list"),
                ChildOf(panel),
            ))
            .id();
        p.root = Some(panel);
        p.list = Some(list);
        if input {
            let mut q = world.query_filtered::<Entity, With<PromptInput>>();
            if let Some(e) = q.iter(world).next() {
                world
                    .resource_mut::<InputFocus>()
                    .set(e, FocusCause::Navigated);
                if let Some(mut t) = world.get_mut::<EditableText>(e) {
                    t.queue_edit(TextEdit::TextEnd(false));
                }
            }
        }
    }
    if p.kind == PromptKind::Project {
        take_search(world, &mut p);
    }
    // typing
    if p.input {
        let mut q = world.query_filtered::<&EditableText, With<PromptInput>>();
        if let Some(t) = q.iter(world).next() {
            let v = t.value().to_string();
            if v != p.query {
                p.query = v;
                p.sel = 0;
                match p.kind {
                    PromptKind::QuickOpen | PromptKind::Outline => refilter_prompt(&mut p),
                    PromptKind::Goto => {
                        let lines = state(world, &p.rel).map_or(1, |s| s.starts.len());
                        p.note = match parse_goto(&p.query) {
                            Some((l, _)) if l >= 1 && l <= lines => format!("Go to line {l}"),
                            _ => format!("Type a line number between 1 and {lines}"),
                        };
                        p.rev += 1;
                    }
                    _ => p.rev += 1,
                }
            }
        }
    }
    // keys and clicks
    let keys: Vec<PKey> = std::mem::take(&mut world.resource_mut::<Popup>().pkeys);
    let clicks: Vec<usize> = std::mem::take(&mut world.resource_mut::<Popup>().row_clicks);
    let mut close = false;
    let mut exec = false;
    for k in keys {
        match k {
            PKey::Esc => close = true,
            PKey::Enter => exec = true,
            PKey::Up => {
                p.sel = p.sel.saturating_sub(1);
                p.rev += 1;
            }
            PKey::Down => {
                p.sel = (p.sel + 1).min(p.shown.len().saturating_sub(1));
                p.rev += 1;
            }
            _ => {}
        }
    }
    for c in clicks {
        p.sel = c.min(p.shown.len().saturating_sub(1));
        exec = true;
    }
    if close {
        world.resource_mut::<Popup>().prompt = Some(p);
        close_prompt(world);
        return;
    }
    if exec {
        let rel = p.rel.clone();
        let keep = exec_prompt(world, &mut p);
        if !keep {
            world.resource_mut::<Popup>().prompt = Some(p);
            close_prompt(world);
            let _ = rel;
            return;
        }
    }
    // the list
    if p.built != p.rev
        && let Some(list) = p.list
    {
        let kids: Vec<Entity> = world
            .get::<Children>(list)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        let snapshot = p.clone();
        ui::build(world, |c, theme| prompt_list(c, theme, list, &snapshot));
        p.built = p.rev;
    }
    world.resource_mut::<Popup>().prompt = Some(p);
}

fn parse_goto(q: &str) -> Option<(usize, usize)> {
    let mut it = q.trim().split([':', ',', ' ']);
    let l = it.next()?.trim().parse::<usize>().ok()?;
    let c = it
        .next()
        .and_then(|c| c.trim().parse::<usize>().ok())
        .unwrap_or(1);
    Some((l, c))
}

/// Does what Enter does in the prompt. `true`: the prompt stays open.
fn exec_prompt(world: &mut World, p: &mut Prompt) -> bool {
    let rel = p.rel.clone();
    match p.kind.clone() {
        PromptKind::Goto => {
            if let Some((l, c)) = parse_goto(&p.query) {
                let lines = state(world, &rel).map_or(1, |s| s.starts.len());
                goto(world, &rel, l.clamp(1, lines), c);
            }
            false
        }
        PromptKind::Rename { offset } => {
            let name = p.query.trim().to_string();
            if name.is_empty() || p.waiting.is_some() {
                return true;
            }
            let Some(abs) = abs_of(world, &rel) else {
                return false;
            };
            let rev = state(world, &rel).map_or(0, |s| s.rev);
            world.resource_mut::<Popup>().renaming = Some((rel.clone(), rev));
            p.waiting = Some(rev);
            p.note = "Renaming...".to_string();
            p.rev += 1;
            with_rt(world, |rt| rt.request_rename(abs, offset, name));
            true
        }
        PromptKind::Project => {
            // the first Enter (or a changed query) searches; the next one opens the selected hit
            if p.waiting != Some(hash_query(&p.query)) {
                search_project(world, p);
                return true;
            }
            choose(world, p)
        }
        _ => choose(world, p),
    }
}

fn hash_query(q: &str) -> u64 {
    super::render_hash(&q)
}

fn choose(world: &mut World, p: &Prompt) -> bool {
    let Some(&(idx, _)) = p.shown.get(p.sel) else {
        return false;
    };
    match p.items[idx].action.clone() {
        PAction::Open(rel) => {
            world.write_message(StudioCommand::OpenDocument { rel, line: None });
        }
        PAction::Goto { rel, line, col } => {
            if rel == p.rel && state(world, &rel).is_some() {
                goto(world, &rel, line, col);
            } else {
                world.write_message(StudioCommand::ScriptGoto { rel, line, col });
            }
        }
    }
    false
}

/// Searches the project's text files (open documents as they are, the rest from disk).
/// The search of the project: the file reading and the matching run on their own thread, the
/// answer is taken by [`prompt_tick`] when it is there.
fn search_project(world: &mut World, p: &mut Prompt) {
    let query = p.query.clone();
    let key = hash_query(&query);
    p.waiting = Some(key);
    p.items.clear();
    p.shown.clear();
    p.sel = 0;
    if query.is_empty() {
        p.note = "Type, then Enter to search the project".to_string();
        p.rev += 1;
        return;
    }
    let (root, files, open): (PathBuf, Vec<String>, Vec<(String, String)>) = {
        let studio = world.resource::<Studio>();
        let Some(s) = studio.session() else { return };
        (
            s.project().root().to_path_buf(),
            s.files().iter().cloned().collect(),
            s.docs()
                .iter()
                .map(|d| (d.rel().to_string(), d.text().to_string()))
                .collect(),
        )
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut texts: Vec<(String, String)> = open;
        for f in files {
            if texts.iter().any(|(r, _)| *r == f) {
                continue;
            }
            let path = root.join(&f);
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.len() > 512 * 1024 || !text_like(&f) {
                continue;
            }
            if let Ok(t) = std::fs::read_to_string(&path) {
                texts.push((f, t));
            }
        }
        let opts = editor::FindOpts {
            query,
            regex: false,
            case: false,
            word: false,
        };
        let hits = editor::search_texts(
            texts.iter().map(|(r, t)| (r.as_str(), t.as_str())),
            &opts,
            300,
        );
        let _ = tx.send(hits);
    });
    world.resource_mut::<Popup>().search = Some((key, std::sync::Mutex::new(rx)));
    p.note = "Searching...".to_string();
    p.rev += 1;
}

/// Takes the answer of the project search, when it came and is for what is typed.
fn take_search(world: &mut World, p: &mut Prompt) {
    let got = {
        let pop = world.resource::<Popup>();
        pop.search
            .as_ref()
            .and_then(|(k, rx)| rx.lock().ok()?.try_recv().ok().map(|r| (*k, r)))
    };
    let Some((key, hits)) = got else { return };
    world.resource_mut::<Popup>().search = None;
    if key != hash_query(&p.query) {
        return;
    }
    p.items.clear();
    match hits {
        Ok(hits) => {
            let n = hits.len();
            for h in hits {
                p.items.push(PItem {
                    label: format!("{}:{}", h.rel, h.line),
                    detail: h.preview,
                    action: PAction::Goto {
                        rel: h.rel,
                        line: h.line,
                        col: h.col,
                    },
                });
            }
            p.note = if n == 0 {
                "No results".to_string()
            } else {
                format!(
                    "{n} result{} \u{b7} Enter opens the selected one",
                    if n == 1 { "" } else { "s" }
                )
            };
        }
        Err(e) => p.note = e,
    }
    p.shown = (0..p.items.len()).map(|i| (i, Vec::new())).collect();
    p.rev += 1;
}

fn text_like(rel: &str) -> bool {
    let ext = rel.rsplit('.').next().unwrap_or_default();
    matches!(
        ext,
        "gobo"
            | "goboi"
            | "wesl"
            | "wgsl"
            | "rs"
            | "ron"
            | "toml"
            | "md"
            | "txt"
            | "json"
            | "yaml"
            | "yml"
    )
}

fn prompt_list(c: &mut Commands, theme: &PrismTheme, list: Entity, p: &Prompt) {
    if !p.note.is_empty() {
        let l = ui::label(
            c,
            theme,
            list,
            TextRole::Small,
            token::TEXT_TERTIARY,
            p.note.clone(),
        );
        c.entity(l).insert(ui::tid("studio.script.prompt.note"));
    }
    let rows = 12;
    let top = p.sel.saturating_sub(rows - 1);
    for (slot, (idx, pos)) in p.shown.iter().enumerate().skip(top).take(rows) {
        let it = &p.items[*idx];
        let selected = slot == p.sel;
        let r = c
            .spawn((
                Node {
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                    column_gap: Val::Px(10.0),
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(if selected {
                    theme.color(token::ACCENT_GRAPH).with_alpha(0.25)
                } else {
                    Color::NONE
                }),
                PromptRow(slot),
                EntityCursor::System(SystemCursorIcon::Pointer),
                ui::tid(format!("studio.script.prompt.row.{slot}")),
                ChildOf(list),
            ))
            .id();
        label_with_marks(c, theme, r, &it.label, pos, TextRole::MonoSmall);
        if !it.detail.is_empty() {
            let d = ui::label(
                c,
                theme,
                r,
                TextRole::Small,
                token::TEXT_TERTIARY,
                it.detail.chars().take(90).collect::<String>(),
            );
            c.entity(d).insert(Node {
                flex_shrink: 1.0,
                ..default()
            });
        }
    }
}

/// A label whose matched chars are in the accent colour.
fn label_with_marks(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    s: &str,
    marks: &[usize],
    role: TextRole,
) {
    let t = c
        .spawn((
            Text::new(""),
            theme.text(role),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            inert(),
            ChildOf(parent),
        ))
        .id();
    let mut run = String::new();
    let mut hot = false;
    let flush = |c: &mut Commands, run: &mut String, hot: bool| {
        if run.is_empty() {
            return;
        }
        c.spawn((
            TextSpan::new(std::mem::take(run)),
            theme.text(role),
            TextColor(if hot {
                theme.color(token::ACCENT_TOOLS)
            } else {
                theme.color(token::TEXT_PRIMARY)
            }),
            ChildOf(t),
        ));
    };
    for (i, ch) in s.chars().enumerate() {
        let m = marks.contains(&i);
        if m != hot {
            flush(c, &mut run, hot);
            hot = m;
        }
        run.push(ch);
    }
    flush(c, &mut run, hot);
}

// ---- the floating layer ----------------------------------------------------------------------

/// The breadcrumb names of the caret: the enclosing symbols of the outline.
pub fn crumbs(st: &EditorState) -> Vec<String> {
    let line = st.line_of(st.primary().head) + 1;
    let mut top: Option<&Symbol> = None;
    let mut member: Option<&Symbol> = None;
    for s in &st.symbols {
        if s.line > line {
            break;
        }
        if s.depth == 0 {
            top = Some(s);
            member = None;
        } else {
            member = Some(s);
        }
    }
    top.into_iter()
        .chain(member)
        .map(|s| s.name.clone())
        .collect()
}

/// The completion list, the tooltip, the signature and the quick fix menu, in the body's coordinates.
fn render_layer(world: &mut World, rel: &str) {
    let Some(body) = first::<Body>(world, |b| b.rel == rel) else {
        return;
    };
    let layer = match first::<PopupLayer>(world, |l| l.rel == rel) {
        Some(l) => l,
        None => world
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    ..default()
                },
                PopupLayer {
                    rel: rel.to_string(),
                },
                GlobalZIndex(40),
                inert(),
                ChildOf(body),
            ))
            .id(),
    };
    let body_size = world
        .get::<ComputedNode>(body)
        .map(|n| n.size() * n.inverse_scale_factor())
        .unwrap_or(Vec2::new(800.0, 600.0));
    let Some(st) = state(world, rel) else { return };
    let (line, vcol) = st.line_vcol(st.primary().head);
    let row = st.row_of.get(line).copied().unwrap_or(0);
    let scroll = st.scroll;
    // the caret in the body's coordinates
    let caret = Vec2::new(
        GUTTER_W + PAD_X + vcol as f32 * ADV - scroll.x,
        PAD_Y + row as f32 * LINE_PX - scroll.y,
    );
    let tip_at = world.resource::<Popup>().tip.as_ref().map(|t| t.at);
    let tip_pos = tip_at.and_then(|at| {
        let st = state(world, rel)?;
        let (l, v) = st.line_vcol(at);
        let r = st.row_of.get(l).copied().unwrap_or(0);
        Some(Vec2::new(
            GUTTER_W + PAD_X + v as f32 * ADV - scroll.x,
            PAD_Y + r as f32 * LINE_PX - scroll.y,
        ))
    });
    let (completion, tip, sig, menu) = {
        let p = world.resource::<Popup>();
        (
            p.completion.clone().filter(|c| c.rel == rel),
            p.tip.clone().filter(|t| t.rel == rel),
            p.sig.clone().filter(|s| s.rel == rel),
            p.menu.clone().filter(|m| m.rel == rel),
        )
    };
    let key = super::render_hash(&(
        completion
            .as_ref()
            .map(|c| (c.sel, c.shown.len(), c.shown.first().map(|s| s.0))),
        tip.as_ref().map(|t| (t.text.clone(), t.at)),
        sig.as_ref().map(|s| (s.sig.label.clone(), s.sig.active)),
        menu.as_ref().map(|m| (m.sel, m.actions.len())),
        (caret.x as i32, caret.y as i32),
        (body_size.x as i32, body_size.y as i32),
    ));
    if world.resource::<Popup>().layer_key == key {
        return;
    }
    world.resource_mut::<Popup>().layer_key = key;
    let kids: Vec<Entity> = world
        .get::<Children>(layer)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
    ui::build(world, |c, theme| {
        let below = |h: f32| -> f32 {
            let y = caret.y + LINE_PX + 2.0;
            if y + h > body_size.y && caret.y - h - 2.0 > 0.0 {
                caret.y - h - 2.0
            } else {
                y
            }
        };
        if let Some(comp) = &completion {
            let rows = comp.shown.len().min(10);
            let top = comp.sel.saturating_sub(rows.saturating_sub(1));
            let h = rows as f32 * 20.0 + 6.0;
            let x = caret.x.min((body_size.x - 330.0).max(0.0)).max(0.0);
            let panel = popup_panel(c, theme, layer, x, below(h), 330.0);
            c.entity(panel).insert(ui::tid("studio.script.completion"));
            for (slot, (idx, marks)) in comp.shown.iter().enumerate().skip(top).take(rows) {
                let it = &comp.items[*idx];
                let r = c
                    .spawn((
                        Node {
                            height: Val::Px(20.0),
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(0.0)),
                            column_gap: Val::Px(8.0),
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(if slot == comp.sel {
                            theme.color(token::ACCENT_GRAPH).with_alpha(0.28)
                        } else {
                            Color::NONE
                        }),
                        ListRow {
                            menu: false,
                            index: slot,
                        },
                        EntityCursor::System(SystemCursorIcon::Pointer),
                        ui::tid(format!("studio.script.completion.row.{slot}")),
                        ChildOf(panel),
                    ))
                    .id();
                let badge = badge_color(it.kind);
                let b = ui::label(
                    c,
                    theme,
                    r,
                    TextRole::MonoSmall,
                    token::TEXT_TERTIARY,
                    it.kind.badge(),
                );
                c.entity(b).insert(TextColor(rgb(badge)));
                label_with_marks(c, theme, r, &it.label, marks, TextRole::MonoSmall);
                if !it.detail.is_empty() {
                    ui::label(
                        c,
                        theme,
                        r,
                        TextRole::Small,
                        token::TEXT_TERTIARY,
                        it.detail.chars().take(40).collect::<String>(),
                    );
                }
            }
            // the documentation of the selected item, beside the list
            if let Some(&(idx, _)) = comp.shown.get(comp.sel) {
                let doc = &comp.items[idx];
                let text = tidy_markdown(&doc.doc);
                let sig = if doc.detail.is_empty() {
                    String::new()
                } else {
                    doc.detail.clone()
                };
                if !text.is_empty() || !sig.is_empty() {
                    let dx = (x + 336.0).min((body_size.x - 280.0).max(0.0));
                    let dp = popup_panel(c, theme, layer, dx, below(h), 280.0);
                    c.entity(dp).insert(ui::tid("studio.script.completion.doc"));
                    if !sig.is_empty() {
                        ui::label(c, theme, dp, TextRole::MonoSmall, token::TEXT_PRIMARY, sig);
                    }
                    if !text.is_empty() {
                        wrapped(c, theme, dp, &text, 280.0);
                    }
                }
            }
        }
        if let Some(t) = &tip {
            let text = tidy_markdown(&t.text);
            let lines = text.lines().count().clamp(1, 14) as f32;
            let at = tip_pos.unwrap_or(caret);
            let h = lines * 16.0 + 10.0;
            let y = if at.y + LINE_PX + h + 4.0 > body_size.y {
                (at.y - h - 4.0).max(0.0)
            } else {
                at.y + LINE_PX + 4.0
            };
            let x = at.x.min((body_size.x - 460.0).max(0.0)).max(0.0);
            let panel = popup_panel(c, theme, layer, x, y, 460.0);
            c.entity(panel).insert(ui::tid("studio.script.hover"));
            let color = if t.diag {
                token::STATUS_ERROR
            } else {
                token::TEXT_PRIMARY
            };
            let color = &color;
            for l in text.lines().take(14) {
                ui::label(
                    c,
                    theme,
                    panel,
                    TextRole::MonoSmall,
                    color.clone(),
                    l.to_string(),
                );
            }
        }
        if let Some(s) = &sig {
            let h = 24.0 + if s.sig.doc.is_empty() { 0.0 } else { 18.0 };
            let y = (caret.y - h - 4.0).max(0.0);
            let x = caret.x.min((body_size.x - 420.0).max(0.0)).max(0.0);
            let panel = popup_panel(c, theme, layer, x, y, 420.0);
            c.entity(panel).insert(ui::tid("studio.script.signature"));
            signature_label(c, theme, panel, &s.sig);
            if !s.sig.doc.is_empty() {
                ui::label(
                    c,
                    theme,
                    panel,
                    TextRole::Small,
                    token::TEXT_TERTIARY,
                    s.sig.doc.lines().next().unwrap_or("").to_string(),
                );
            }
        }
        if let Some(m) = &menu {
            let h = m.actions.len().min(8) as f32 * 22.0 + 6.0;
            let x = caret.x.min((body_size.x - 320.0).max(0.0)).max(0.0);
            let panel = popup_panel(c, theme, layer, x, below(h), 320.0);
            c.entity(panel).insert(ui::tid("studio.script.actions"));
            for (i, a) in m.actions.iter().enumerate().take(8) {
                let r = c
                    .spawn((
                        Node {
                            height: Val::Px(22.0),
                            padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(if i == m.sel {
                            theme.color(token::ACCENT_GRAPH).with_alpha(0.28)
                        } else {
                            Color::NONE
                        }),
                        ListRow {
                            menu: true,
                            index: i,
                        },
                        EntityCursor::System(SystemCursorIcon::Pointer),
                        ui::tid(format!("studio.script.actions.row.{i}")),
                        ChildOf(panel),
                    ))
                    .id();
                ui::label(
                    c,
                    theme,
                    r,
                    TextRole::Small,
                    token::TEXT_PRIMARY,
                    a.title.clone(),
                );
            }
        }
    });
    // a click on a row of the completion list or the menu
    let clicks: Vec<(bool, usize)> = std::mem::take(&mut world.resource_mut::<Popup>().clicks);
    for (menu, i) in clicks {
        if menu {
            if let Some(m) = world.resource_mut::<Popup>().menu.as_mut() {
                m.sel = i;
            }
            choose_menu(world, rel);
        } else {
            if let Some(c) = world.resource_mut::<Popup>().completion.as_mut() {
                c.sel = i;
            }
            accept_completion(world, rel);
        }
    }
}

fn badge_color(k: ItemKind) -> [u8; 3] {
    highlight::color(match k {
        ItemKind::Function => TokenClass::Function,
        ItemKind::Variable => TokenClass::Variable,
        ItemKind::Type => TokenClass::Type,
        ItemKind::Module => TokenClass::Namespace,
        ItemKind::Keyword => TokenClass::KeywordControl,
        ItemKind::Snippet => TokenClass::KeywordDecl,
        ItemKind::Value => TokenClass::Constant,
        ItemKind::Other => TokenClass::Punctuation,
    })
}

fn popup_panel(
    c: &mut Commands,
    theme: &PrismTheme,
    layer: Entity,
    x: f32,
    y: f32,
    w: f32,
) -> Entity {
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(x),
            top: Val::Px(y),
            width: Val::Px(w),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(3.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
        BackgroundColor(theme.color(token::SURFACE_FLOAT)),
        BorderColor::all(theme.color(token::BORDER_DEFAULT)),
        ChildOf(layer),
    ))
    .id()
}

/// Markdown as plain lines: fences and bold markers go, the rest stays.
pub fn tidy_markdown(s: &str) -> String {
    s.lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .map(|l| l.replace("**", "").replace('`', ""))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn wrapped(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: &str, width: f32) {
    let t = c
        .spawn((
            Text::new(text.lines().take(10).collect::<Vec<_>>().join("\n")),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            Node {
                max_width: Val::Px(width - 12.0),
                ..default()
            },
            inert(),
            ChildOf(parent),
        ))
        .id();
    let _ = t;
}

fn signature_label(c: &mut Commands, theme: &PrismTheme, parent: Entity, sig: &Signature) {
    let t = c
        .spawn((
            Text::new(""),
            theme.text(TextRole::MonoSmall),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            inert(),
            ChildOf(parent),
        ))
        .id();
    let chars: Vec<char> = sig.label.chars().collect();
    let (a, b) = sig
        .params
        .get(sig.active)
        .copied()
        .unwrap_or((chars.len(), chars.len()));
    let part = |from: usize, to: usize| {
        chars[from.min(chars.len())..to.min(chars.len())]
            .iter()
            .collect::<String>()
    };
    for (s, hot) in [
        (part(0, a), false),
        (part(a, b), true),
        (part(b, chars.len()), false),
    ] {
        if s.is_empty() {
            continue;
        }
        c.spawn((
            TextSpan::new(s),
            theme.text(TextRole::MonoSmall),
            TextColor(if hot {
                theme.color(token::ACCENT_TOOLS)
            } else {
                theme.color(token::TEXT_SECONDARY)
            }),
            ChildOf(t),
        ));
    }
}

#[allow(dead_code)]
fn _unused(_: &ScriptDiag, _: Icon) {}
