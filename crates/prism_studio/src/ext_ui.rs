//! Editor extensions in the Studio (K2): the extension host (`prism_studio_core::ext`) wired to the
//! window. Commands in the palette, shortcuts and the Tools menu, dockable panels drawn from the
//! `ui` module's widget trees, a "Generate…" form, viewport tools with gizmos, asset kinds,
//! hooks, and the Problems the extensions' errors go to.
//!
//! ```text
//! packages (editor-tool) ──▶ ExtHost (one Gobo VM each) ──▶ registrations ──▶ palette / menu / dock
//!        ▲                        │ one call = one undo step                    panels / tool / form
//!        └ hot reload (0.5 s)     └ errors ──▶ Problems (owner `ext:<id>`)
//! ```
//!
//! Every edit an extension makes goes through the document manager inside the call
//! ([`prism_studio_core::ext`]); this module only lends the session for the call, shows what came
//! back and keeps the rest of the Studio (hierarchy, details, viewport) in step.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::input::ButtonInput;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::shell::commands::{Command, RegisterCommand};
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, NotesChanged, NumberSpec, spawn_notes_field, spawn_number_field, spawn_toggle_field,
};
use bevy_prism::inspector_core::{ErrorEntry, ErrorLog};
use gobo_host::Value;
use prism_studio_core::ext::ctx::{GeneratorReg, ParamTy};
use prism_studio_core::ext::widget::{Kind as WKind, Widget, parse_color};
use prism_studio_core::ext::{
    self, Effect as ExtEffect, Env, ExtHost, Gizmo, Settings, Shape, Status, settings,
};
use prism_studio_core::pkg::Permission;

use crate::commands::{Effect, StudioCommand, toast_err, toast_ok};
use crate::dock::{DockCmd, DockState};
use crate::model::Studio;
use crate::ui;
use crate::viewport::model::{PackButton, PackSection, ViewportCmd};

/// How often the extensions' folders are looked at for edits.
const POLL: Duration = Duration::from_millis(500);
/// The prefix of a dock panel id an extension made: `ext.<package>.<panel>`.
pub const PANEL_PREFIX: &str = "ext.";

// ---- commands --------------------------------------------------------------------------------

/// The argument a widget's handler gets.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    /// Nothing (a button).
    None,
    /// A number (a slider, a switch as 0 or 1, a list's index).
    Num(f64),
    /// Text (a text field).
    Text(String),
}

/// What the form of a generator asks.
#[derive(Clone, Debug, PartialEq)]
pub enum GenEvent {
    /// A parameter changed.
    Set(String, Arg),
    /// Generate.
    Run,
    /// Close the form.
    Cancel,
}

/// Which hook fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookKind {
    Save,
    PlayStart,
    PlayStop,
}

/// What the extensions' UI asks of the Studio.
#[derive(Clone, Debug, PartialEq)]
pub enum ExtCmd {
    /// Run a command of an extension (palette, shortcut, menu, toolbar).
    Run {
        ext: String,
        func: String,
        title: String,
    },
    /// A widget of an extension's panel was used.
    Event {
        ext: String,
        func: String,
        arg: Arg,
        /// From a slider or a text field: the panel is not rebuilt under the hand that edits it.
        input: bool,
    },
    /// Open a generator's form.
    Generate { ext: String, id: String },
    /// The generator form.
    Gen(GenEvent),
    /// Choose the viewport tool (`None`: the Studio's own).
    SetTool(Option<(String, String)>),
    /// Show or hide a layer of a package (`package id/layer id`), as the Show menu does.
    SetLayer { key: String, on: bool },
    /// Flip a layer of a package.
    ToggleLayer { key: String },
    /// A pointer event of the active tool: where it landed on the ground plane, what it hit.
    Pointer {
        kind: String,
        button: i64,
        at: [f32; 3],
        hit: bool,
        handle: String,
        /// `[shift, ctrl, alt]`.
        mods: [bool; 3],
    },
    /// Draw the active tool again.
    Redraw,
    /// A hook of the extensions.
    Hook { kind: HookKind, arg: String },
    /// Turn an extension on or off for this project.
    Enable { ext: String, on: bool },
    /// Approve (or take back) the permissions an extension declares.
    Approve { ext: String, on: bool },
}

// ---- state -----------------------------------------------------------------------------------

/// The form of a generator being filled in.
pub struct GenDialog {
    pub ext: String,
    pub generator: GeneratorReg,
    pub values: BTreeMap<String, Value>,
}

/// An entry the extensions put in the menu bar (the Tools menu): `Tools/Array…`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub id: String,
    /// The submenu path and the title: `["Array…"]` or `["Dungeon", "Generate…"]`.
    pub path: Vec<String>,
    pub ext: String,
    pub func: String,
    pub title: String,
}

/// What the rendered tree of a panel was made from.
#[derive(Clone, Copy, Default)]
struct PanelSeen {
    /// The tree's shape (no input values).
    structure: u64,
    /// The whole tree.
    full: u64,
    /// What it depends on outside itself (state, selection, reloads).
    inputs: u64,
}

/// What drawing the overlays cost (see [`ExtState::overlay_cost`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayCost {
    pub last: Duration,
    pub worst: Duration,
    pub draws: u64,
}

/// The extension host and what the window knows of it. Not `Send` (a VM per extension).
pub struct ExtState {
    pub host: ExtHost,
    pub settings: Settings,
    /// What the host was last synced from.
    key: Option<u64>,
    polled: Instant,
    /// The tool in use: `(package, tool id)`.
    pub tool: Option<(String, String)>,
    /// What ends the tool in use (see [`ToolGuard`]).
    guard: ToolGuard,
    /// What the tool's `draw` drew last.
    pub gizmos: Vec<Gizmo>,
    /// What the extensions' overlays drew last (`editor::overlay`): shown whatever the tool.
    pub overlay: Vec<Gizmo>,
    /// What the overlays were drawn for (documents, selection, the extensions' state).
    overlay_key: Option<u64>,
    /// How long the overlays took the last time they were drawn, the longest so far, and how many
    /// times they were drawn (the scripted checks read these; an overlay runs on every change of
    /// a document, the selection or its state, so it has to stay cheap).
    pub overlay_cost: OverlayCost,
    /// The generator form on screen.
    pub form: Option<GenDialog>,
    panels: HashMap<String, PanelSeen>,
    /// The kinds the session was given (`(id, pattern)`).
    kinds: Vec<(String, String)>,
    gen_seen: u64,
    /// An input widget caused the next rebuild.
    from_input: bool,
    problems: u64,
    dirty_prev: HashSet<String>,
    /// The dirty set one tick before `dirty_prev`: a save is applied before the tick that sees the command, so the documents that were dirty are in this one.
    dirty_prev2: HashSet<String>,
    save_seen: u8,
    playing_prev: bool,
    tool_inputs: u64,
    /// What the calls said (`print`, `log::*`), newest last.
    pub log: Vec<String>,
    /// The last error that was shown as a toast.
    pub last_error: Option<String>,
    /// How many calls the Studio made (the scripted check reads it).
    pub ran: u64,
}

/// What ends an extension's viewport tool, whatever the extension does: its package's panels
/// closing or going behind another tab (a tool lives with the panels it was started from), the
/// person choosing one of the Studio's own tools (or another pack's tool replacing it), or **Esc**.
/// Ending it clears its gizmos and its preview layer. One tool is active at a time.
#[derive(Default)]
struct ToolGuard {
    /// A panel of the tool's package was on screen since the tool began.
    panel_seen: bool,
}

impl ExtState {
    pub fn new() -> ExtState {
        ExtState {
            host: ExtHost::new(),
            settings: Settings::default(),
            key: None,
            polled: Instant::now(),
            tool: None,
            guard: ToolGuard::default(),
            gizmos: Vec::new(),
            overlay: Vec::new(),
            overlay_key: None,
            overlay_cost: OverlayCost::default(),
            form: None,
            panels: HashMap::new(),
            kinds: Vec::new(),
            gen_seen: u64::MAX,
            from_input: false,
            problems: u64::MAX,
            dirty_prev: HashSet::new(),
            dirty_prev2: HashSet::new(),
            save_seen: 0,
            playing_prev: false,
            tool_inputs: 0,
            log: Vec::new(),
            last_error: None,
            ran: 0,
        }
    }
}

impl Default for ExtState {
    fn default() -> Self {
        ExtState::new()
    }
}

/// The titles of the panels the extensions registered (the dock asks for a panel's title without
/// the world).
static TITLES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// The dock id of a panel of an extension.
pub fn panel_id(ext: &str, panel: &str) -> String {
    format!("{PANEL_PREFIX}{ext}.{panel}")
}

/// `(ext, panel)` of a dock id, when it is one.
pub fn split_panel_id(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix(PANEL_PREFIX)?;
    // the package id has dots itself (`prism.array-tool`): the panel is what follows the last one
    rest.rsplit_once('.')
}

/// The title of an extension panel (the id's last part until the extension has registered it).
pub fn panel_title(id: &str) -> String {
    let t = TITLES.lock().unwrap_or_else(|p| p.into_inner());
    t.get(id)
        .cloned()
        .or_else(|| split_panel_id(id).map(|(_, p)| p.to_string()))
        .unwrap_or_default()
}

// ---- plugin ----------------------------------------------------------------------------------

pub fn plugin(app: &mut App) {
    app.init_non_send::<ExtState>()
        .add_observer(on_number)
        .add_observer(on_toggle)
        .add_observer(on_text)
        .add_systems(
            Update,
            (tick, apply, sync_panels, sync_form)
                .chain()
                .after(crate::apply_commands),
        )
        .register_command_provider(commands_of);
}

/// The palette's entries for the running extensions: their commands, "Generate…", the panels
/// and the tools.
pub(crate) fn commands_of(world: &World) -> Vec<Command> {
    let Some(st) = world.get_non_send::<ExtState>() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (e, regs) in st.host.all_regs() {
        for c in &regs.commands {
            let cmd = StudioCommand::Ext(ExtCmd::Run {
                ext: e.id.clone(),
                func: c.handler.clone(),
                title: c.title.clone(),
            });
            out.push(
                Command::message(format!("ext.{}.{}", e.id, c.id), c.title.clone(), cmd)
                    .keywords(&format!("extension,{},{}", e.name, e.id)),
            );
        }
        for g in &regs.generators {
            out.push(
                Command::message(
                    format!("ext.{}.generate.{}", e.id, g.id),
                    format!("Generate: {}", g.title),
                    StudioCommand::Ext(ExtCmd::Generate {
                        ext: e.id.clone(),
                        id: g.id.clone(),
                    }),
                )
                .keywords(&format!("generator,extension,{}", e.name)),
            );
        }
        for p in &regs.panels {
            out.push(
                Command::message(
                    format!("ext.{}.panel.{}", e.id, p.id),
                    format!("Open panel: {}", p.title),
                    StudioCommand::Dock(DockCmd::Open(panel_id(&e.id, &p.id))),
                )
                .keywords(&format!("extension,{}", e.name)),
            );
        }
        for t in &regs.tools {
            out.push(
                Command::message(
                    format!("ext.{}.tool.{}", e.id, t.id),
                    format!("Tool: {}", t.title),
                    StudioCommand::Ext(ExtCmd::SetTool(Some((e.id.clone(), t.id.clone())))),
                )
                .keywords(&format!("viewport,extension,{}", e.name)),
            );
        }
    }
    out
}

// ---- the tick: sync, reload, problems, shortcuts, hooks ------------------------------------------

fn mounts_key(studio: &Studio, settings: &Settings) -> u64 {
    let mut h = DefaultHasher::new();
    if let Some(s) = studio.session() {
        s.project().root().hash(&mut h);
        for m in s.project().packages() {
            (&m.id, m.version.to_string(), &m.dir, &m.hash).hash(&mut h);
            m.manifest.is_some().hash(&mut h);
        }
    }
    settings.disabled.hash(&mut h);
    for (id, p) in &settings.approved {
        id.hash(&mut h);
        for p in p {
            p.id().hash(&mut h);
        }
    }
    h.finish()
}

/// The menu entries the running extensions ask for.
pub fn menu_items(st: &ExtState) -> Vec<MenuItem> {
    let mut v = Vec::new();
    for (e, regs) in st.host.all_regs() {
        for c in &regs.commands {
            if let Some(path) = &c.menu {
                v.push(MenuItem {
                    id: format!("ext.{}.{}", e.id, c.id),
                    path: path.split('/').map(str::to_string).collect(),
                    ext: e.id.clone(),
                    func: c.handler.clone(),
                    title: c.title.clone(),
                });
            }
        }
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn tick(
    mut studio: ResMut<Studio>,
    mut st: NonSendMut<ExtState>,
    log: Option<ResMut<ErrorLog>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    focus: Option<Res<InputFocus>>,
    editables: Query<(), With<EditableText>>,
    dock: Option<Res<DockState>>,
    mut out: MessageWriter<StudioCommand>,
) {
    // 0. a tool ends with its panels (closed, or behind another tab), and with Esc; the choice of
    // another tool ends it in `apply`
    if let Some((ext, _)) = st.tool.clone() {
        let typing = focus
            .as_ref()
            .and_then(|f| f.get())
            .is_some_and(|e| editables.get(e).is_ok());
        let prefix = format!("{}{ext}.", PANEL_PREFIX);
        let panels_visible = dock.as_ref().is_some_and(|d| {
            d.layout
                .panels()
                .iter()
                .any(|p| p.starts_with(&prefix) && d.layout.visible(p))
        });
        if panels_visible {
            st.guard.panel_seen = true;
        }
        let esc = !typing
            && keys
                .as_ref()
                .is_some_and(|k| k.just_pressed(KeyCode::Escape));
        if (st.guard.panel_seen && !panels_visible) || esc {
            out.write(StudioCommand::Ext(ExtCmd::SetTool(None)));
        }
    }
    // 1. the packages of the project
    let open = studio.is_open();
    let root = studio.session().map(|s| s.project().root().to_path_buf());
    if open && st.key.is_none() {
        st.settings = root.as_deref().map(settings::load).unwrap_or_default();
    }
    let key = open.then(|| mounts_key(&studio, &st.settings));
    if key != st.key {
        st.key = key;
        let (mounts, root) = match (studio.session(), &root) {
            (Some(s), Some(r)) => (s.project().packages().to_vec(), r.clone()),
            _ => (Vec::new(), std::path::PathBuf::new()),
        };
        let settings = st.settings.clone();
        st.host.sync(&root, &mounts, &settings);
        if !open {
            st.tool = None;
            st.gizmos.clear();
            st.form = None;
            st.panels.clear();
        }
        // a tool of an extension that is gone
        if let Some((e, t)) = st.tool.clone()
            && !st
                .host
                .get(&e)
                .and_then(|x| x.regs())
                .is_some_and(|r| r.tools.iter().any(|x| x.id == t))
        {
            st.tool = None;
            st.gizmos.clear();
        }
        sync_titles(&st);
    }
    // 2. edits of the extensions' scripts (linked dev packages and installed ones alike)
    if open && st.polled.elapsed() >= POLL {
        st.polled = Instant::now();
        if !st.host.poll_reload().is_empty() {
            sync_titles(&st);
            if st.tool.is_some() {
                out.write(StudioCommand::Ext(ExtCmd::Redraw));
            }
        }
    }
    // 2b. the asset kinds the extensions registered
    let kinds: Vec<(String, String)> = st
        .host
        .all_regs()
        .flat_map(|(_, r)| r.kinds.iter().map(|k| (k.id.clone(), k.ext.clone())))
        .collect();
    if kinds != st.kinds {
        st.kinds = kinds.clone();
        if let Some(s) = studio.session.as_mut() {
            s.set_extension_kinds(&kinds);
            studio.revs.pages += 1;
        }
    }
    let open_as: Vec<(String, String, String)> = st
        .host
        .all_regs()
        .flat_map(|(e, r)| {
            r.kinds.iter().filter_map(|k| {
                k.open_as
                    .as_ref()
                    .map(|p| (k.ext.clone(), e.id.clone(), panel_id(&e.id, p)))
            })
        })
        .collect();
    if open_as != studio.ext_open_as {
        studio.ext_open_as = open_as;
    }
    // 3. the menu (the native bar reads it from the Studio)
    let items = menu_items(&st);
    if items != studio.ext_menu {
        studio.ext_menu = items;
    }
    // 3a. what the Show menu and the viewport bar list: the packs' layers and tool buttons
    {
        let (sections, buttons) = pack_view(&st, open, dock.as_deref());
        if studio.viewport.pack_sections != sections {
            studio.viewport.pack_sections = sections;
        }
        if studio.viewport.pack_buttons != buttons {
            studio.viewport.pack_buttons = buttons;
            studio.revs.doc += 1;
        }
    }
    // 3b. the layers: drawn again when what they draw from changed
    {
        let key = open.then(|| overlay_key(&studio, &st));
        if key != st.overlay_key {
            st.overlay_key = key;
            st.refresh_overlays(&mut studio);
        }
    }
    // 4. problems
    let sig = problems_sig(&st);
    if sig != st.problems {
        st.problems = sig;
        if let Some(mut log) = log {
            let keep: Vec<ErrorEntry> = log
                .entries()
                .iter()
                .filter(|e| !e.owner.starts_with("ext:"))
                .cloned()
                .collect();
            if keep.len() != log.entries().len() {
                log.clear();
                for e in keep {
                    log.push(e);
                }
            }
            for p in st.host.problems() {
                let mut e = ErrorEntry::host(format!("ext:{}", p.ext), p.message.clone());
                e.file = p.file.clone();
                e.line = p.line.map(|l| l as u32);
                log.push(e);
            }
        }
    }
    if !open {
        return;
    }
    // 5. shortcuts
    if let Some(keys) = keys {
        let typing = focus
            .as_ref()
            .and_then(|f| f.get())
            .is_some_and(|e| editables.contains(e));
        if !typing {
            for (e, regs) in st.host.all_regs() {
                for c in &regs.commands {
                    if let Some(sc) = &c.shortcut
                        && chord_pressed(sc, &keys)
                    {
                        out.write(StudioCommand::Ext(ExtCmd::Run {
                            ext: e.id.clone(),
                            func: c.handler.clone(),
                            title: c.title.clone(),
                        }));
                    }
                }
            }
        }
    }
    // 6. hooks: the game starts or stops; documents were saved
    let playing = studio
        .session()
        .is_some_and(|s| s.play().state().is_active());
    if playing != st.playing_prev {
        st.playing_prev = playing;
        out.write(StudioCommand::Ext(ExtCmd::Hook {
            kind: if playing {
                HookKind::PlayStart
            } else {
                HookKind::PlayStop
            },
            arg: String::new(),
        }));
    }
    let dirty: HashSet<String> = studio
        .session()
        .map(|s| s.docs().dirty().into_iter().collect())
        .unwrap_or_default();
    if st.save_seen > 0 {
        st.save_seen -= 1;
        let still_open: HashSet<String> = studio
            .session()
            .map(|s| s.docs().iter().map(|d| d.rel().to_string()).collect())
            .unwrap_or_default();
        let mut saved: Vec<&String> = st
            .dirty_prev2
            .iter()
            .chain(st.dirty_prev.iter())
            .filter(|r| !dirty.contains(*r) && still_open.contains(*r))
            .collect();
        saved.sort();
        saved.dedup();
        for r in saved {
            out.write(StudioCommand::Ext(ExtCmd::Hook {
                kind: HookKind::Save,
                arg: r.clone(),
            }));
        }
    }
    st.dirty_prev2 = std::mem::replace(&mut st.dirty_prev, dirty);
    // 7. the tool follows the selection and its own state
    if let Some((e, _)) = &st.tool {
        let mut h = DefaultHasher::new();
        studio.scene.selection.hash(&mut h);
        st.host.get(e).map(|x| x.state_rev()).hash(&mut h);
        let now = h.finish();
        if now != st.tool_inputs {
            st.tool_inputs = now;
            out.write(StudioCommand::Ext(ExtCmd::Redraw));
        }
    }
}

fn problems_sig(st: &ExtState) -> u64 {
    let mut h = DefaultHasher::new();
    for p in st.host.problems() {
        (&p.ext, &p.file, p.line, &p.message).hash(&mut h);
    }
    h.finish()
}

fn sync_titles(st: &ExtState) {
    let mut t = TITLES.lock().unwrap_or_else(|p| p.into_inner());
    t.clear();
    for (e, regs) in st.host.all_regs() {
        for p in &regs.panels {
            t.insert(panel_id(&e.id, &p.id), p.title.clone());
        }
    }
}

/// `cmd+shift+a`: whether the chord went down this frame.
fn chord_pressed(chord: &str, keys: &ButtonInput<KeyCode>) -> bool {
    let mut want = [false; 4]; // cmd, shift, alt, ctrl
    let mut key = None;
    for part in chord.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "cmd" | "super" | "meta" => want[0] = true,
            "shift" => want[1] = true,
            "alt" | "option" => want[2] = true,
            "ctrl" | "control" => want[3] = true,
            k => key = key_code(k),
        }
    }
    let Some(key) = key else { return false };
    let held = |a: KeyCode, b: KeyCode| keys.pressed(a) || keys.pressed(b);
    let have = [
        held(KeyCode::SuperLeft, KeyCode::SuperRight),
        held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
        held(KeyCode::AltLeft, KeyCode::AltRight),
        held(KeyCode::ControlLeft, KeyCode::ControlRight),
    ];
    keys.just_pressed(key) && want == have
}

fn key_code(k: &str) -> Option<KeyCode> {
    use KeyCode as K;
    const LETTERS: [KeyCode; 26] = [
        K::KeyA,
        K::KeyB,
        K::KeyC,
        K::KeyD,
        K::KeyE,
        K::KeyF,
        K::KeyG,
        K::KeyH,
        K::KeyI,
        K::KeyJ,
        K::KeyK,
        K::KeyL,
        K::KeyM,
        K::KeyN,
        K::KeyO,
        K::KeyP,
        K::KeyQ,
        K::KeyR,
        K::KeyS,
        K::KeyT,
        K::KeyU,
        K::KeyV,
        K::KeyW,
        K::KeyX,
        K::KeyY,
        K::KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        K::Digit0,
        K::Digit1,
        K::Digit2,
        K::Digit3,
        K::Digit4,
        K::Digit5,
        K::Digit6,
        K::Digit7,
        K::Digit8,
        K::Digit9,
    ];
    const FUNCTION: [KeyCode; 12] = [
        K::F1,
        K::F2,
        K::F3,
        K::F4,
        K::F5,
        K::F6,
        K::F7,
        K::F8,
        K::F9,
        K::F10,
        K::F11,
        K::F12,
    ];
    let b = k.as_bytes();
    if b.len() == 1 {
        return match b[0] {
            c @ b'a'..=b'z' => Some(LETTERS[(c - b'a') as usize]),
            c @ b'0'..=b'9' => Some(DIGITS[(c - b'0') as usize]),
            _ => None,
        };
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<usize>().ok())
        && (1..=12).contains(&n)
    {
        return Some(FUNCTION[n - 1]);
    }
    Some(match k {
        "space" => K::Space,
        "enter" => K::Enter,
        "escape" | "esc" => K::Escape,
        "tab" => K::Tab,
        "delete" | "backspace" => K::Backspace,
        "comma" => K::Comma,
        "period" => K::Period,
        _ => return None,
    })
}

// ---- running calls ---------------------------------------------------------------------------

/// What a call asked the Studio to do afterwards.
#[derive(Default)]
struct Follow {
    fx: Vec<Effect>,
    cmds: Vec<StudioCommand>,
}

fn revision_sum(studio: &Studio) -> Option<u64> {
    studio
        .session()
        .map(|s| s.docs().iter().map(|d| d.revision()).sum::<u64>())
}

/// What the layers are drawn from: the documents' revisions, the selection, each extension's
/// state, and what the Show menu says.
fn overlay_key(studio: &Studio, st: &ExtState) -> u64 {
    let mut h = DefaultHasher::new();
    revision_sum(studio).hash(&mut h);
    studio
        .session()
        .map(|s| s.docs().active().map(str::to_string))
        .hash(&mut h);
    studio.scene.selection.hash(&mut h);
    let v = &studio.viewport;
    (v.hide_all, v.only_selected).hash(&mut h);
    for (e, r) in st.host.all_regs() {
        if !r.layers.is_empty() {
            (&e.id, e.state_rev(), r.layers.len()).hash(&mut h);
            for l in &r.layers {
                v.layer_shown(&format!("{}/{}", e.id, l.id)).hash(&mut h);
            }
        }
    }
    h.finish()
}

/// The sections of the Show menu and the buttons of the viewport bar the packs ask for now.
fn pack_view(
    st: &ExtState,
    open: bool,
    dock: Option<&DockState>,
) -> (Vec<PackSection>, Vec<PackButton>) {
    let mut sections = Vec::new();
    let mut buttons = Vec::new();
    if !open {
        return (sections, buttons);
    }
    for (e, regs) in st.host.all_regs() {
        if !regs.layers.is_empty() {
            sections.push(PackSection {
                ext: e.id.clone(),
                name: e.name.clone(),
                layers: regs
                    .layers
                    .iter()
                    .map(|l| (l.id.clone(), l.title.clone(), l.default_on))
                    .collect(),
            });
        }
        for cmd in regs.commands.iter().filter(|c| c.toolbar.is_some()) {
            buttons.push(PackButton {
                id: format!("ext.{}.{}", e.id, cmd.id),
                title: cmd.title.clone(),
                glyph: cmd.toolbar.clone(),
                active: false,
                cmd: ExtCmd::Run {
                    ext: e.id.clone(),
                    func: cmd.handler.clone(),
                    title: cmd.title.clone(),
                },
            });
        }
        // a tool shows in the bar while it is the active one, and (when its package gave it a
        // glyph) while a panel of its package is on screen
        let prefix = format!("{PANEL_PREFIX}{}.", e.id);
        let panel_on = dock.is_some_and(|d| {
            d.layout
                .panels()
                .iter()
                .any(|p| p.starts_with(&prefix) && d.layout.visible(p))
        });
        for t in &regs.tools {
            let active = st.tool.as_ref() == Some(&(e.id.clone(), t.id.clone()));
            if active || (t.glyph.is_some() && panel_on) {
                buttons.push(PackButton {
                    id: format!("ext.{}.tool.{}", e.id, t.id),
                    title: t.title.clone(),
                    glyph: t.glyph.clone(),
                    active,
                    cmd: ExtCmd::SetTool(if active {
                        None
                    } else {
                        Some((e.id.clone(), t.id.clone()))
                    }),
                });
            }
        }
    }
    (sections, buttons)
}

impl ExtState {
    /// Calls the `draw` of every layer that is shown and keeps the gizmos they drew. A layer that
    /// is switched off (or hidden by "Hide all") is not called at all.
    fn refresh_overlays(&mut self, studio: &mut Studio) {
        let regs: Vec<(String, ext::ctx::LayerReg)> = self
            .host
            .all_regs()
            .flat_map(|(e, r)| r.layers.iter().map(|o| (e.id.clone(), o.clone())))
            .filter(|(e, l)| studio.viewport.layer_shown(&format!("{e}/{}", l.id)))
            .collect();
        let mut gizmos = Vec::new();
        let mut follow = Follow::default();
        let started = Instant::now();
        for (e, o) in regs {
            if let Some(r) = self.invoke(studio, &e, &o.draw, &[], &o.title, &mut follow) {
                gizmos.extend(r.out.gizmos);
            }
        }
        let took = started.elapsed();
        self.overlay_cost = OverlayCost {
            last: took,
            worst: self.overlay_cost.worst.max(took),
            draws: self.overlay_cost.draws + 1,
        };
        self.overlay = gizmos;
    }

    /// Runs one function of an extension as one undo step, lends it the session and the
    /// selection, and keeps the Studio in step with what it changed. Errors become a toast (and a
    /// Problems entry: the host noted it).
    fn invoke(
        &mut self,
        studio: &mut Studio,
        ext: &str,
        func: &str,
        args: &[Value],
        label: &str,
        follow: &mut Follow,
    ) -> Option<ext::CallResult> {
        let selection = studio.scene.selection.clone();
        let before = revision_sum(studio);
        {
            // what the Show menu says, for `editor::only_selected` and `editor::layer_visible`
            let layers: BTreeMap<String, bool> = self
                .host
                .get(ext)
                .and_then(|e| e.regs())
                .map(|r| {
                    r.layers
                        .iter()
                        .map(|l| {
                            (
                                l.id.clone(),
                                studio.viewport.layer_on(&format!("{ext}/{}", l.id)),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            self.host
                .set_view(ext, studio.viewport.only_selected, layers);
        }
        let (result, selection_after, changed_sel) = {
            let session = studio.session.as_mut()?;
            let mut env = Env {
                session,
                selection,
                selection_changed: false,
            };
            let r = self.host.call(&mut env, ext, func, args, label);
            (r, env.selection, env.selection_changed)
        };
        self.ran += 1;
        if before != revision_sum(studio) {
            studio.revs.bar += 1;
            studio.sync_scene();
            studio.scene.revs.details += 1;
        }
        if changed_sel {
            studio.scene.selection = selection_after;
            studio.scene.anchor = studio.scene.selection.last().cloned();
            studio.scene.revs.details += 1;
            studio.scene.revs.rows += 1;
        }
        match result {
            Ok(r) => {
                self.log.extend(r.out.log.iter().cloned());
                if self.log.len() > 200 {
                    let n = self.log.len() - 200;
                    self.log.drain(..n);
                }
                for e in &r.out.effects {
                    match e {
                        ExtEffect::OpenPanel(p) => follow
                            .cmds
                            .push(StudioCommand::Dock(DockCmd::Open(panel_id(ext, p)))),
                        ExtEffect::ClosePanel(p) => follow
                            .cmds
                            .push(StudioCommand::Dock(DockCmd::Close(panel_id(ext, p)))),
                        ExtEffect::ActivateTool(t) => follow.cmds.push(StudioCommand::Ext(
                            ExtCmd::SetTool(t.clone().map(|t| (ext.to_string(), t))),
                        )),
                        ExtEffect::SetLayer(layer, on) => {
                            follow.cmds.push(StudioCommand::Ext(ExtCmd::SetLayer {
                                key: format!("{ext}/{layer}"),
                                on: *on,
                            }))
                        }
                        ExtEffect::Toast(t) => follow.fx.push(toast_ok(label, t.clone())),
                        ExtEffect::PlayCall(method, params) => {
                            // fire and forget; nothing runs when no game is linked
                            if let Some(client) = studio.session().and_then(|s| s.play().client())
                                && let Ok(p) = serde_json::from_str(params)
                            {
                                let _ =
                                    client.call(method, p, std::time::Duration::from_millis(400));
                            }
                        }
                        ExtEffect::OpenDocument(rel) => {
                            follow.cmds.push(StudioCommand::OpenDocument {
                                rel: rel.clone(),
                                line: None,
                            });
                        }
                    }
                }
                Some(r)
            }
            Err(e) => {
                self.last_error = Some(e.clone());
                follow.fx.push(toast_err(&format!("{label} failed"), e));
                None
            }
        }
    }

    fn tool_reg(&self) -> Option<(String, ext::ctx::ToolReg)> {
        let (e, t) = self.tool.as_ref()?;
        let reg = self
            .host
            .get(e)?
            .regs()?
            .tools
            .iter()
            .find(|x| &x.id == t)?
            .clone();
        Some((e.clone(), reg))
    }

    /// Calls the tool's `draw` and keeps the gizmos it drew.
    fn redraw(&mut self, studio: &mut Studio, follow: &mut Follow) {
        let Some((e, t)) = self.tool_reg() else {
            self.gizmos.clear();
            return;
        };
        self.gizmos = self
            .invoke(studio, &e, &t.draw, &[], &t.title, follow)
            .map(|r| r.out.gizmos)
            .unwrap_or_default();
    }
}

fn args_of(a: &Arg) -> Vec<Value> {
    match a {
        Arg::None => Vec::new(),
        Arg::Num(n) => vec![Value::Float(*n)],
        Arg::Text(t) => vec![Value::Str(t.clone())],
    }
}

/// Runs the extension commands of this frame.
fn apply(
    mut reader: MessageReader<StudioCommand>,
    mut studio: ResMut<Studio>,
    mut st: NonSendMut<ExtState>,
    mut commands: Commands,
) {
    let batch: Vec<StudioCommand> = reader.read().cloned().collect();
    if batch.is_empty() {
        return;
    }
    let mut follow = Follow::default();
    let mut redraw = false;
    for cmd in batch {
        let c = match cmd {
            StudioCommand::Save | StudioCommand::SaveAll => {
                st.save_seen = 2;
                continue;
            }
            StudioCommand::Ext(c) => c,
            StudioCommand::Viewport(ViewportCmd::SetTool(_)) => {
                // one tool at a time: the Studio's own tool ends the pack's
                if st.tool.is_some() {
                    st.tool = None;
                    st.guard = ToolGuard::default();
                    st.gizmos.clear();
                }
                continue;
            }
            StudioCommand::OpenDocument { rel, .. } => {
                // a file of a kind an extension edits in its panel: the panel opens on it
                let hit = studio
                    .ext_open_as
                    .iter()
                    .find(|(pattern, _, _)| rel.ends_with(pattern.as_str()))
                    .cloned();
                if let Some((_, ext, panel)) = hit {
                    if let Some(e) = st.host.get_mut(&ext) {
                        e.set_state("asset", Value::Str(rel));
                    }
                    commands.write_message(StudioCommand::Dock(DockCmd::Open(panel)));
                }
                continue;
            }
            _ => continue,
        };
        match c {
            ExtCmd::Run { ext, func, title } => {
                st.invoke(&mut studio, &ext, &func, &[], &title, &mut follow);
                redraw = true;
            }
            ExtCmd::Event {
                ext,
                func,
                arg,
                input,
            } => {
                if let Some(rest) = func.strip_prefix("@gen:") {
                    // the generator form's own widgets
                    let ev = match rest {
                        "run" => GenEvent::Run,
                        "cancel" => GenEvent::Cancel,
                        name => GenEvent::Set(name.to_string(), arg),
                    };
                    commands.write_message(StudioCommand::Ext(ExtCmd::Gen(ev)));
                    continue;
                }
                st.from_input = input;
                let label = func.rsplit("::").next().unwrap_or(&func).to_string();
                st.invoke(
                    &mut studio,
                    &ext,
                    &func,
                    &args_of(&arg),
                    &label,
                    &mut follow,
                );
                redraw = true;
            }
            ExtCmd::Generate { ext, id } => {
                let g = st
                    .host
                    .get(&ext)
                    .and_then(|e| e.regs())
                    .and_then(|r| r.generators.iter().find(|g| g.id == id).cloned());
                if let Some(g) = g {
                    let values = g
                        .params
                        .iter()
                        .map(|p| (p.name.clone(), p.default.clone()))
                        .collect();
                    st.form = Some(GenDialog {
                        ext,
                        generator: g,
                        values,
                    });
                }
            }
            ExtCmd::Gen(GenEvent::Cancel) => st.form = None,
            ExtCmd::Gen(GenEvent::Set(name, arg)) => {
                if let Some(d) = &mut st.form
                    && let Some(p) = d.generator.params.iter().find(|p| p.name == name)
                {
                    let v = match (&p.ty, &arg) {
                        (ParamTy::Int { min, max }, Arg::Num(n)) => {
                            Value::Int((n.round() as i64).clamp(*min, *max))
                        }
                        (ParamTy::Float { min, max }, Arg::Num(n)) => {
                            Value::Float(n.clamp(*min, *max))
                        }
                        (ParamTy::Bool, Arg::Num(n)) => Value::Bool(*n != 0.0),
                        (ParamTy::Text, Arg::Text(t)) => Value::Str(t.clone()),
                        (ParamTy::Choice(items), Arg::Num(n)) => {
                            Value::Str(items.get(*n as usize).cloned().unwrap_or_default())
                        }
                        _ => continue,
                    };
                    d.values.insert(name, v);
                }
            }
            ExtCmd::Gen(GenEvent::Run) => {
                let Some(d) = st.form.take() else { continue };
                let selection = studio.scene.selection.clone();
                let result = {
                    let Some(session) = studio.session.as_mut() else {
                        continue;
                    };
                    let mut env = Env {
                        session,
                        selection,
                        selection_changed: false,
                    };
                    st.host
                        .run_generator(&mut env, &d.ext, &d.generator.id, &d.values)
                };
                st.ran += 1;
                studio.revs.bar += 1;
                studio.sync_scene();
                studio.scene.revs.details += 1;
                match result {
                    Ok(r) => {
                        for e in &r.out.effects {
                            match e {
                                ExtEffect::OpenDocument(rel) => {
                                    follow.cmds.push(StudioCommand::OpenDocument {
                                        rel: rel.clone(),
                                        line: None,
                                    });
                                }
                                ExtEffect::Toast(t) => {
                                    follow.fx.push(toast_ok(&d.generator.title, t.clone()));
                                }
                                _ => {}
                            }
                        }
                    }
                    Err(e) => {
                        st.last_error = Some(e.clone());
                        follow
                            .fx
                            .push(toast_err(&format!("{} failed", d.generator.title), e));
                    }
                }
            }
            ExtCmd::SetTool(t) => {
                st.tool = t;
                st.guard = ToolGuard::default();
                st.gizmos.clear();
                redraw = true;
            }
            ExtCmd::SetLayer { key, on } => {
                if studio.viewport.layer_on(&key) != on {
                    studio.viewport.layers.insert(key, on);
                }
            }
            ExtCmd::ToggleLayer { key } => {
                let on = studio.viewport.layer_on(&key);
                studio.viewport.layers.insert(key, !on);
            }
            ExtCmd::Pointer {
                kind,
                button,
                at,
                hit,
                handle,
                mods,
            } => {
                if let Some((e, t)) = st.tool_reg() {
                    let p = ext::api::pointer_value(
                        &kind, button, at, hit, &handle, mods[0], mods[1], mods[2],
                    );
                    st.invoke(&mut studio, &e, &t.pointer, &[p], &t.title, &mut follow);
                    redraw = true;
                }
            }
            ExtCmd::Redraw => redraw = true,
            ExtCmd::Hook { kind, arg } => {
                let calls: Vec<(String, String)> = st
                    .host
                    .all_regs()
                    .flat_map(|(e, r)| {
                        let list = match kind {
                            HookKind::Save => &r.on_save,
                            HookKind::PlayStart => &r.on_play_start,
                            HookKind::PlayStop => &r.on_play_stop,
                        };
                        list.iter().map(|f| (e.id.clone(), f.clone()))
                    })
                    .collect();
                for (e, f) in calls {
                    let args: Vec<Value> = if kind == HookKind::Save {
                        vec![Value::Str(arg.clone())]
                    } else {
                        Vec::new()
                    };
                    st.invoke(&mut studio, &e, &f, &args, "hook", &mut follow);
                }
            }
            ExtCmd::Enable { ext, on } => {
                if let Some(root) = studio.session().map(|s| s.project().root().to_path_buf()) {
                    match settings::set_enabled(&root, &ext, on) {
                        Ok(s) => st.settings = s,
                        Err(e) => follow
                            .fx
                            .push(toast_err("Could not save the setting", e.to_string())),
                    }
                    studio.revs.pages += 1;
                }
            }
            ExtCmd::Approve { ext, on } => {
                if let Some(root) = studio.session().map(|s| s.project().root().to_path_buf()) {
                    let declared: Vec<Permission> = st
                        .host
                        .get(&ext)
                        .map(|e| e.declared.clone())
                        .unwrap_or_default();
                    let perms = if on { declared } else { Vec::new() };
                    match settings::approve(&root, &ext, &perms) {
                        Ok(s) => st.settings = s,
                        Err(e) => follow
                            .fx
                            .push(toast_err("Could not save the approval", e.to_string())),
                    }
                    studio.revs.pages += 1;
                }
            }
        }
    }
    if redraw && st.tool.is_some() {
        st.redraw(&mut studio, &mut follow);
    }
    for c in follow.cmds {
        commands.write_message(c);
    }
    crate::run_effects(follow.fx, &mut commands);
}

// ---- panels ----------------------------------------------------------------------------------

/// Marks a dock body as the body of an extension panel; [`sync_panels`] fills it.
pub fn mark_body(world: &mut World, body: Entity, id: &str) {
    world.entity_mut(body).insert(ExtPanel(id.to_string()));
}

/// A dock body an extension fills.
#[derive(Component)]
pub struct ExtPanel(pub String);

/// The content an extension drew into a body (so the next rebuild removes it).
#[derive(Component)]
struct ExtContent;

/// The widget a handler belongs to.
#[derive(Component, Clone)]
struct ExtEvent {
    ext: String,
    func: String,
}

fn panel_inputs(studio: &Studio, st: &ExtState, ext: &str) -> u64 {
    let mut h = DefaultHasher::new();
    studio.scene.selection.hash(&mut h);
    studio.scene.revs.details.hash(&mut h);
    if let Some(e) = st.host.get(ext) {
        (
            e.state_rev(),
            e.reloads,
            st.host.generation,
            e.approved.len(),
        )
            .hash(&mut h);
    }
    h.finish()
}

fn sync_panels(world: &mut World) {
    let bodies: Vec<(Entity, String)> = {
        let mut q = world.query::<(Entity, &ExtPanel)>();
        q.iter(world).map(|(e, p)| (e, p.0.clone())).collect()
    };
    for (body, id) in bodies {
        let Some((ext, panel)) = split_panel_id(&id).map(|(a, b)| (a.to_string(), b.to_string()))
        else {
            continue;
        };
        if !world
            .get_resource::<DockState>()
            .is_some_and(|d| d.shown(&id))
        {
            continue;
        }
        // what it depends on
        let (inputs, status, build) = {
            let studio = world.resource::<Studio>();
            let st = world.non_send::<ExtState>();
            let e = st.host.get(&ext);
            (
                panel_inputs(studio, st, &ext),
                e.map(|e| e.status == Status::Disabled),
                e.and_then(|e| e.regs())
                    .and_then(|r| r.panels.iter().find(|p| p.id == panel))
                    .map(|p| p.build.clone()),
            )
        };
        let seen = world.non_send::<ExtState>().panels.get(&id).copied();
        let from_input = world.non_send::<ExtState>().from_input;
        if seen.map(|s| s.inputs) == Some(inputs) && !from_input {
            continue;
        }
        // the tree
        let tree: Result<Widget, String> = match (status, build) {
            (_, Some(build)) => {
                let mut follow = Follow::default();
                let r = world.resource_scope::<Studio, _>(|world, mut studio| {
                    let mut st = world.non_send_mut::<ExtState>();
                    st.invoke(&mut studio, &ext, &build, &[], "panel", &mut follow)
                });
                for c in follow.cmds {
                    world.write_message(c);
                }
                match r.and_then(|r| r.tree) {
                    Some(t) => Ok(t),
                    None => Err("The panel did not build; see the error in Problems.".into()),
                }
            }
            (Some(true), None) => Err(format!(
                "{ext} is turned off in this project (Marketplace > Installed)."
            )),
            _ => Err(format!(
                "{ext} is not running, so its panel is not available."
            )),
        };
        let (structure, full) = match &tree {
            Ok(t) => (t.structure_fingerprint(), t.fingerprint()),
            Err(e) => {
                let mut h = DefaultHasher::new();
                e.hash(&mut h);
                (h.finish(), h.finish())
            }
        };
        world.non_send_mut::<ExtState>().from_input = false;
        let rebuild = match seen {
            None => true,
            Some(s) => s.structure != structure || (s.full != full && !from_input),
        };
        world.non_send_mut::<ExtState>().panels.insert(
            id.clone(),
            PanelSeen {
                structure,
                full,
                inputs,
            },
        );
        if !rebuild {
            continue;
        }
        despawn_content(world, body);
        ui::build(world, |c, theme| match &tree {
            Ok(w) => {
                let root = c
                    .spawn((
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            padding: UiRect::all(Val::Px(10.0)),
                            row_gap: Val::Px(6.0),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                        ExtContent,
                        ui::tid(format!("ext.{ext}.{panel}")),
                        ChildOf(body),
                    ))
                    .id();
                render(c, theme, root, w, &ext, &mut Ids::default());
            }
            Err(why) => {
                let l = ui::label(
                    c,
                    theme,
                    body,
                    TextRole::Caption,
                    token::TEXT_SECONDARY,
                    why,
                );
                c.entity(l).insert((
                    ExtContent,
                    Node {
                        margin: UiRect::all(Val::Px(12.0)),
                        ..default()
                    },
                ));
            }
        });
    }
}

fn despawn_content(world: &mut World, body: Entity) {
    let kids: Vec<Entity> = world
        .get::<Children>(body)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        if world.get::<ExtContent>(k).is_some() {
            world.entity_mut(k).despawn();
        }
    }
}

// ---- the generator form ----------------------------------------------------------------------

fn wnode(kind: WKind, text: &str, props: &[(&str, String)], kids: Vec<Widget>) -> Widget {
    Widget {
        kind,
        text: text.to_string(),
        props: props
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect(),
        kids,
    }
}

/// The widget tree of a generator's form: its parameters, then Generate and Cancel.
fn form_tree(d: &GenDialog) -> Widget {
    let mut kids = vec![wnode(
        WKind::Text,
        &d.generator.title,
        &[("font_size", "15".into())],
        vec![],
    )];
    for p in &d.generator.params {
        let cur = d.values.get(&p.name).cloned().unwrap_or(p.default.clone());
        let on = format!("@gen:{}", p.name);
        let label = wnode(WKind::Text, &p.label, &[], vec![]);
        let field = match &p.ty {
            ParamTy::Int { min, max } => wnode(
                WKind::Slider,
                "",
                &[
                    ("id", p.name.clone()),
                    ("min", min.to_string()),
                    ("max", max.to_string()),
                    ("step", "1".into()),
                    ("precision", "0".into()),
                    ("value", cur.as_i64().unwrap_or(*min).to_string()),
                    ("on_change", on),
                ],
                vec![],
            ),
            ParamTy::Float { min, max } => wnode(
                WKind::Slider,
                "",
                &[
                    ("id", p.name.clone()),
                    ("min", min.to_string()),
                    ("max", max.to_string()),
                    ("step", ((max - min) / 100.0).to_string()),
                    ("precision", "2".into()),
                    ("value", cur.as_f64().unwrap_or(*min).to_string()),
                    ("on_change", on),
                ],
                vec![],
            ),
            ParamTy::Bool => wnode(
                WKind::Toggle,
                "",
                &[
                    ("id", p.name.clone()),
                    ("on", matches!(cur, Value::Bool(true)).to_string()),
                    ("on_change", on),
                ],
                vec![],
            ),
            ParamTy::Text => wnode(
                WKind::TextInput,
                "",
                &[
                    ("id", p.name.clone()),
                    ("value", cur.as_str().unwrap_or("").to_string()),
                    ("on_change", on),
                ],
                vec![],
            ),
            ParamTy::Choice(items) => wnode(
                WKind::List,
                &items.join("\n"),
                &[
                    ("id", p.name.clone()),
                    (
                        "selected",
                        items
                            .iter()
                            .position(|i| Some(i.as_str()) == cur.as_str())
                            .unwrap_or(0)
                            .to_string(),
                    ),
                    ("on_change", on),
                ],
                vec![],
            ),
        };
        kids.push(wnode(
            WKind::Row,
            "",
            &[("gap", "8".into())],
            vec![label, field],
        ));
    }
    kids.push(wnode(
        WKind::Row,
        "",
        &[("gap", "8".into())],
        vec![
            wnode(
                WKind::Button,
                "Generate",
                &[
                    ("id", "generate".into()),
                    ("kind", "primary".into()),
                    ("on_click", "@gen:run".into()),
                ],
                vec![],
            ),
            wnode(
                WKind::Button,
                "Cancel",
                &[("id", "cancel".into()), ("on_click", "@gen:cancel".into())],
                vec![],
            ),
        ],
    ));
    wnode(WKind::Column, "", &[("gap", "8".into())], kids)
}

/// The form's overlay.
#[derive(Component)]
struct FormRoot;

fn sync_form(world: &mut World) {
    let want = world
        .non_send::<ExtState>()
        .form
        .as_ref()
        .map(|d| (form_tree(d), d.ext.clone()));
    let seen = world.non_send::<ExtState>().gen_seen;
    let now = want
        .as_ref()
        .map_or(0, |(t, _)| t.structure_fingerprint() | 1);
    if now == seen || (want.is_none() && seen == u64::MAX) {
        return;
    }
    world.non_send_mut::<ExtState>().gen_seen = now;
    let old: Vec<Entity> = {
        let mut q = world.query_filtered::<Entity, With<FormRoot>>();
        q.iter(world).collect()
    };
    for e in old {
        world.entity_mut(e).despawn();
    }
    let Some((tree, ext)) = want else { return };
    ui::build(world, |c, theme| {
        let root = c
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    top: Val::Px(120.0),
                    margin: UiRect::left(Val::Px(-190.0)),
                    width: Val::Px(380.0),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(14.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(10.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                BorderColor::all(theme.color(token::BORDER_DEFAULT)),
                GlobalZIndex(200),
                FormRoot,
                ui::tid("ext.generate"),
                Name::new("ext.generate"),
            ))
            .id();
        render(c, theme, root, &tree, &ext, &mut Ids::default());
    });
}

// ---- drawing a widget tree -------------------------------------------------------------------

/// Numbers the widgets that have no `id`, so a tree gets stable test ids.
#[derive(Default)]
struct Ids(u32);

impl Ids {
    fn next(&mut self, w: &Widget, ext: &str) -> String {
        self.0 += 1;
        let id = w.id();
        if id.is_empty() {
            format!("ext.{ext}.w{}", self.0)
        } else {
            format!("ext.{ext}.{id}")
        }
    }
}

fn px(w: &Widget, key: &str) -> Val {
    w.num(key).map_or(Val::Auto, Val::Px)
}

fn qualified(f: &str) -> String {
    if f.starts_with('@') {
        f.to_string()
    } else {
        ExtHost::callback(f)
    }
}

fn event(ext: &str, func: Option<&str>, arg: Arg) -> Option<StudioCommand> {
    Some(StudioCommand::Ext(ExtCmd::Event {
        ext: ext.to_string(),
        func: qualified(func?),
        arg,
        input: false,
    }))
}

fn handler(ext: &str, func: Option<&str>) -> Option<ExtEvent> {
    Some(ExtEvent {
        ext: ext.to_string(),
        func: qualified(func?),
    })
}

fn render(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    w: &Widget,
    ext: &str,
    ids: &mut Ids,
) {
    let id = ids.next(w, ext);
    match w.kind {
        WKind::Panel | WKind::Column | WKind::Row | WKind::Scroll => {
            let gap = w.num("gap").unwrap_or(6.0);
            let pad = w.num("padding").unwrap_or(0.0);
            let mut node = Node {
                flex_direction: if w.kind == WKind::Row {
                    FlexDirection::Row
                } else {
                    FlexDirection::Column
                },
                align_items: if w.kind == WKind::Row {
                    AlignItems::Center
                } else {
                    AlignItems::Stretch
                },
                row_gap: Val::Px(gap),
                column_gap: Val::Px(gap),
                padding: UiRect::all(Val::Px(pad)),
                width: px(w, "width"),
                height: px(w, "height"),
                flex_grow: w.num("grow").unwrap_or(0.0),
                flex_shrink: 0.0,
                ..default()
            };
            if w.kind == WKind::Scroll {
                node.overflow = Overflow::scroll_y();
                node.flex_shrink = 1.0;
                node.min_height = Val::Px(0.0);
            }
            let mut e = c.spawn((node, ui::tid(id), ChildOf(parent)));
            if let Some(bg) = w.prop("background").and_then(parse_color) {
                e.insert(BackgroundColor(Color::srgba(bg[0], bg[1], bg[2], bg[3])));
            }
            let me = e.id();
            for k in &w.kids {
                render(c, theme, me, k, ext, ids);
            }
        }
        WKind::Text => {
            let t = ui::label(
                c,
                theme,
                parent,
                TextRole::Body,
                token::TEXT_PRIMARY,
                &w.text,
            );
            if let Some(col) = w.prop("color").and_then(parse_color) {
                c.entity(t)
                    .insert(TextColor(Color::srgba(col[0], col[1], col[2], col[3])));
            }
            if let Some(s) = w.num("font_size") {
                c.entity(t).insert(TextFont {
                    font_size: bevy::text::FontSize::Px(s),
                    ..default()
                });
            }
            c.entity(t).insert(ui::tid(id));
        }
        WKind::Image => {
            // The asset path as a caption until a panel can show a project image.
            let l = ui::label(
                c,
                theme,
                parent,
                TextRole::Caption,
                token::TEXT_SECONDARY,
                format!("\u{25a7} {}", w.text),
            );
            c.entity(l).insert(ui::tid(id));
        }
        WKind::Button => {
            let Some(cmd) = event(ext, w.prop("on_click"), Arg::None) else {
                ui::label(
                    c,
                    theme,
                    parent,
                    TextRole::Caption,
                    token::TEXT_SECONDARY,
                    &w.text,
                );
                return;
            };
            let kind = match w.prop("kind") {
                Some("primary") => ButtonKind::Primary,
                Some("ghost") => ButtonKind::Ghost,
                _ => ButtonKind::Secondary,
            };
            let on = w.prop("enabled") != Some("false");
            ui::button(c, theme, parent, id, &w.text, None, None, kind, cmd, on);
        }
        WKind::Slider | WKind::Toggle | WKind::TextInput | WKind::List | WKind::Progress => {
            let label = if w.kind == WKind::Toggle {
                w.text.as_str()
            } else {
                w.prop("label").unwrap_or("")
            };
            let host = if label.is_empty() {
                parent
            } else {
                let r = c
                    .spawn((
                        Node {
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(8.0),
                            min_height: Val::Px(26.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        ChildOf(parent),
                    ))
                    .id();
                ui::label(c, theme, r, TextRole::Caption, token::TEXT_SECONDARY, label);
                r
            };
            match w.kind {
                WKind::Slider => {
                    let spec = NumberSpec {
                        min: w.num("min"),
                        max: w.num("max"),
                        step: w.num("step"),
                        precision: w.num("precision").map_or(2, |p| p as usize),
                        pillar: Pillar::Tools,
                        ..default()
                    };
                    let value = w.num("value").unwrap_or(0.0);
                    let f = spawn_number_field(c, theme, host, id, spec, value);
                    c.entity(f).insert(Node {
                        flex_grow: 1.0,
                        min_width: Val::Px(90.0),
                        ..default()
                    });
                    if let Some(h) = handler(ext, w.prop("on_change")) {
                        c.entity(f).insert(h);
                    }
                }
                WKind::Toggle => {
                    let on = w.prop("on").or_else(|| w.prop("value")) == Some("true");
                    let f = spawn_toggle_field(c, theme, host, id, on, None, Pillar::Tools);
                    if let Some(h) = handler(ext, w.prop("on_change")) {
                        c.entity(f).insert(h);
                    }
                }
                WKind::TextInput => {
                    let f =
                        spawn_notes_field(c, theme, host, id, w.prop("value").unwrap_or(""), 1.0);
                    c.entity(f).insert(Node {
                        flex_grow: 1.0,
                        ..default()
                    });
                    if let Some(h) = handler(ext, w.prop("on_change")) {
                        c.entity(f).insert(h);
                    }
                }
                WKind::List => {
                    let col = c
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.0,
                                ..default()
                            },
                            ui::tid(id.clone()),
                            ChildOf(host),
                        ))
                        .id();
                    let sel = w.num("selected").map(|s| s as usize);
                    for (i, line) in w.text.lines().enumerate() {
                        match event(ext, w.prop("on_change"), Arg::Num(i as f64)) {
                            Some(cmd) => {
                                let kind = if Some(i) == sel {
                                    ButtonKind::Primary
                                } else {
                                    ButtonKind::Ghost
                                };
                                ui::button(
                                    c,
                                    theme,
                                    col,
                                    format!("{id}.{i}"),
                                    line,
                                    None,
                                    None,
                                    kind,
                                    cmd,
                                    true,
                                );
                            }
                            None => {
                                ui::label(c, theme, col, TextRole::Body, token::TEXT_PRIMARY, line);
                            }
                        }
                    }
                }
                _ => {
                    let v = w.num("value").unwrap_or(0.0).clamp(0.0, 1.0);
                    let bar = c
                        .spawn((
                            Node {
                                height: Val::Px(6.0),
                                flex_grow: 1.0,
                                min_width: Val::Px(60.0),
                                border_radius: BorderRadius::all(Val::Px(3.0)),
                                ..default()
                            },
                            BackgroundColor(theme.color(token::SURFACE_HIGH)),
                            ui::tid(id),
                            ChildOf(host),
                        ))
                        .id();
                    c.spawn((
                        Node {
                            width: Val::Percent(v * 100.0),
                            height: Val::Percent(100.0),
                            border_radius: BorderRadius::all(Val::Px(3.0)),
                            ..default()
                        },
                        BackgroundColor(theme.color(token::ACCENT_TOOLS)),
                        ChildOf(bar),
                    ));
                }
            }
        }
    }
}

fn on_number(ev: On<ValueChange<f32>>, q: Query<&ExtEvent>, mut out: MessageWriter<StudioCommand>) {
    if let Ok(h) = q.get(ev.source) {
        out.write(StudioCommand::Ext(ExtCmd::Event {
            ext: h.ext.clone(),
            func: h.func.clone(),
            arg: Arg::Num(f64::from(ev.value)),
            input: true,
        }));
    }
}

fn on_toggle(
    ev: On<ValueChange<bool>>,
    q: Query<&ExtEvent>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Ok(h) = q.get(ev.source) {
        out.write(StudioCommand::Ext(ExtCmd::Event {
            ext: h.ext.clone(),
            func: h.func.clone(),
            arg: Arg::Num(if ev.value { 1.0 } else { 0.0 }),
            input: true,
        }));
    }
}

fn on_text(ev: On<NotesChanged>, q: Query<&ExtEvent>, mut out: MessageWriter<StudioCommand>) {
    if let Ok(h) = q.get(ev.entity) {
        out.write(StudioCommand::Ext(ExtCmd::Event {
            ext: h.ext.clone(),
            func: h.func.clone(),
            arg: Arg::Text(ev.text.replace(['\n', '\r'], "")),
            input: true,
        }));
    }
}

// ---- the viewport's side -----------------------------------------------------------------------

/// Whether a tool of an extension is in use.
pub fn tool_active(world: &World) -> bool {
    world
        .get_non_send::<ExtState>()
        .is_some_and(|s| s.tool.is_some())
}

/// What a pointer event over the viewport is, for the active tool: the point on the ground plane
/// (`y = 0`), and the handle under the pointer if there is one. Returns the command to send.
pub fn pointer_cmd(
    world: &World,
    view: &crate::viewport::camera::View,
    kind: &str,
    pos: Vec2,
    button: i64,
    mods: [bool; 3],
) -> Option<StudioCommand> {
    let st = world.get_non_send::<ExtState>()?;
    st.tool.as_ref()?;
    let ground = crate::viewport::ground_hit(view, pos);
    let mut handle = String::new();
    let mut best = 12.0_f32 * view.dpi.max(1.0);
    for g in &st.gizmos {
        if let Shape::Handle { id, at } = &g.shape
            && let Some(p) = view.project(Vec3::from(*at))
        {
            let d = p.distance(pos);
            if d < best {
                best = d;
                handle = id.clone();
            }
        }
    }
    let at = ground.unwrap_or(Vec3::ZERO);
    Some(StudioCommand::Ext(ExtCmd::Pointer {
        kind: kind.to_string(),
        button,
        at: at.to_array(),
        hit: ground.is_some(),
        handle,
        mods,
    }))
}

// ---- asset kinds -------------------------------------------------------------------------------

/// What the extensions show for the selected asset in Properties: the card of its kind (the
/// thumbnail function) and its inspector, as widget trees, with the package that made them.
pub fn asset_extras(
    world: &mut World,
    studio: &mut Studio,
    path: &str,
) -> Option<(String, Vec<Widget>)> {
    let mut st = world.get_non_send_mut::<ExtState>()?;
    let found = st.host.all_regs().find_map(|(e, r)| {
        r.kinds
            .iter()
            .find(|k| path.ends_with(k.ext.as_str()))
            .map(|k| (e.id.clone(), k.clone()))
    })?;
    let (ext, kind) = found;
    let mut follow = Follow::default();
    let mut trees = Vec::new();
    for func in [kind.thumbnail.as_ref(), kind.inspector.as_ref()]
        .into_iter()
        .flatten()
    {
        let arg = [Value::Str(path.to_string())];
        if let Some(t) = st
            .invoke(studio, &ext, func, &arg, &kind.title, &mut follow)
            .and_then(|r| r.tree)
        {
            trees.push(t);
        }
    }
    for c in follow.cmds {
        world.write_message(c);
    }
    (!trees.is_empty()).then_some((ext, trees))
}

/// Draws a widget tree an extension built into `parent`.
pub fn render_tree(c: &mut Commands, theme: &PrismTheme, parent: Entity, w: &Widget, ext: &str) {
    let root = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(12.0)),
                row_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    render(c, theme, root, w, ext, &mut Ids::default());
}
