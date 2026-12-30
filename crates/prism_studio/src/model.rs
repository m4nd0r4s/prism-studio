//! The Studio's state: the open project (if any), the per-user recents, the prompts, and what the
//! document view shows. One Bevy resource, [`Studio`]; everything that is not Bevy is in
//! `prism_studio_core`.
//!
//! **Change detection is the redraw budget.** The Studio draws no frame while nothing changes, so
//! a system that only reads uses `Res<Studio>`, and a system that mutates marks the resource
//! changed only when it really changed something. The UI regions rebuild from
//! [`Studio::revs`]: a counter per region, bumped by whoever changed what the region shows.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use prism_studio_core::Waker;
use prism_studio_core::config::{self, Recents};
use prism_studio_core::document::Resolution;
use prism_studio_core::session::Session;

use crate::dialogs::{DialogBackend, PendingDialog};

/// What the document view shows for the active document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// The values of a RON document as a tree of fields (plain text: the text field).
    #[default]
    Values,
    /// The text, with line numbers.
    Text,
    /// A scene's viewport (S5): the Edit World seen by the editor camera. Other documents show
    /// their values in this mode.
    Viewport,
    /// A data asset's fields with their source tags, its parent and where it is used (S9). Other
    /// documents show their values in this mode.
    Data,
    /// A script's editor (S11): highlighting, diagnostics, go to. Other documents show their
    /// values in this mode.
    Script,
    /// A UI document's visual editor (U2): canvas, palette and layout controls. Other documents show
    /// their values in this mode.
    Ui,
    /// A style sheet's editor (U2): tokens and classes. Other documents show their values.
    Style,
    /// An input map's editor (U3): actions, bindings and the live test. Other documents show their
    /// values.
    Input,
    /// A shader graph's node editor (I7): canvas, add-node menu, Properties of the node. Other
    /// documents show their values.
    Graph,
}

/// A question the user has to answer before the Studio goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// Closing a document with unsaved changes.
    CloseDocument(String),
    /// Closing the project (or opening another) with unsaved documents.
    CloseProject,
    /// Quitting with unsaved documents.
    Quit,
    /// A file changed on disk under a document with unsaved edits.
    External(String),
    /// The name of a new folder or material, or the new name of an asset (S3).
    Name,
    /// Deleting assets that something uses (S3): lists them.
    DeleteAssets,
    /// Open documents have unsaved changes an asset operation would rewrite (S3).
    SaveFirst,
    /// Stopping (or restarting) a game that has live edits: keep them or discard them (PM1).
    KeepLive,
    /// Opening a project a crash left autosaves in: restore them per document (S10).
    Recover,
}

/// What the user chose in a [`Prompt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Save what is unsaved, then do it.
    Save,
    /// Do it and lose the unsaved changes.
    Discard,
    /// Do not do it.
    Cancel,
    /// An external change: keep my version.
    KeepMine,
    /// An external change: take theirs.
    TakeTheirs,
    /// An external change: decide later.
    Later,
}

/// One counter per region of the UI: the region rebuilds when its counter moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Revs {
    /// The hub (no project open).
    pub hub: u64,
    /// The project bar, the tabs and the toolbar.
    pub bar: u64,
    /// The document view.
    pub doc: u64,
    /// The prompts.
    pub prompts: u64,
    /// The Studio pages of the shell.
    pub pages: u64,
    /// The first-run tour's overlay.
    pub tour: u64,
}

/// A message for the user that is not a toast: what the hub shows after a failed open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// What went wrong, one line.
    pub text: String,
}

/// A project being opened or created on a background thread (the window never waits for it).
pub struct Opening {
    /// The project's directory.
    pub path: PathBuf,
    /// Its name as the hub shows it while it opens.
    pub name: String,
    /// A new project (scaffold first) rather than an existing one.
    pub new: bool,
    /// When it started.
    pub since: std::time::Instant,
    /// The name of the sample being opened (a throwaway copy), if it is one.
    pub sample: Option<String>,
    pub(crate) rx: std::sync::Mutex<std::sync::mpsc::Receiver<Result<Session, String>>>,
}

/// How the document view is arranged, apart from the document itself.
#[derive(Clone, Debug, Default)]
pub struct DocView {
    /// Values or Text.
    pub mode: ViewMode,
    /// Containers the user opened or closed by hand: `"<rel>::<path>"` to expanded.
    pub toggled: HashMap<String, bool>,
    /// A line to show and mark in the text view: `(rel, line)`.
    pub focus_line: Option<(String, usize)>,
    /// A place the script editor moves its caret to once it exists: `(rel, line, column)` (S11).
    pub goto: Option<(String, usize, usize)>,
    /// The pinned Game tab is the active one (SH3), rather than a document.
    pub game: bool,
    /// A click on the Game view captured input: the keyboard and mouse go to the game, `Esc`
    /// releases it (SH3, forwarded since S13).
    pub game_capture: bool,
    /// The Game view's resolution (S13).
    pub game_preset: crate::game_view::GamePreset,
}

/// What a prompt's Save or Discard goes on to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    /// Close this document.
    CloseDocument(String),
    /// Close the project, then open this one (or just close it).
    CloseProject(Option<PathBuf>),
    /// Exit.
    Quit,
}

/// The Studio.
#[derive(Resource)]
pub struct Studio {
    /// The open project, if any.
    pub session: Option<Session>,
    /// The projects opened before, most recent first.
    pub recents: Recents,
    /// Where per-user state lives (`None`: nowhere to save).
    pub config_dir: Option<PathBuf>,
    /// Wakes the event loop from another thread.
    pub wake: Waker,
    /// What the hub says about the last failed open.
    pub notice: Option<Notice>,
    /// Questions waiting for an answer, the first is shown.
    pub prompts: VecDeque<Prompt>,
    /// What to do once the first prompt is answered with Save or Discard.
    pub after: Option<After>,
    /// The document view's arrangement.
    pub view: DocView,
    /// The UI regions' counters.
    pub revs: Revs,
    /// Documents whose external-change prompt was decided with *later*.
    pub deferred: HashSet<String>,
    /// Where Cargo puts its output for the next builds (`None`: the project's own `target/`).
    pub target_dir: Option<PathBuf>,
    /// The asset browser (S3).
    pub browser: crate::browser::Browser,
    /// How the native dialogs are shown (the operating system's; a fake in tests and the check).
    pub dialogs: DialogBackend,
    /// A dialog the user has not answered yet (the hub shows it).
    pub dialog: Option<PendingDialog>,
    /// A project being opened or created in the background (the hub shows it).
    pub opening: Option<Opening>,
    /// The scene the Hierarchy shows, and its selection (S4).
    pub scene: crate::scene_model::SceneState,
    /// The viewport's settings: tool, space, snapping, shading, grid (S5).
    pub viewport: crate::viewport::model::ViewportSettings,
    /// Data assets (S9): the parsed chains.
    pub data: crate::data_model::DataState,
    /// The visual UI editor (U2).
    pub ui: crate::ui_editor::model::UiEditor,
    /// What the editor extensions put in the menu bar (K2); `ext_ui::tick` keeps it.
    pub ext_menu: Vec<crate::ext_ui::MenuItem>,
    /// The file patterns an extension opens in its own panel: `(pattern, package, panel id)`.
    pub ext_open_as: Vec<(String, String, String)>,
    /// The input editor (U3).
    pub input: crate::input_editor::model::InputEditor,
    /// The graph editor (I7).
    /// The analysis of the project's Gobo scripts: diagnostics, tokens, the type table (S11).
    pub scripts: crate::scripts::ScriptsView,
    /// The Console's filter and the Live page's folding (S7).
    pub play_view: crate::play_ui::PlayView,
    /// The Profiler tab (I8).
    pub profiler: crate::profiler_ui::ProfilerView,
    /// The Sound panel (S9).
    pub sound: crate::sound_editor::SoundView,
    /// The Mercado panel (Pavio M5 A).
    pub economy: crate::economy_ui::EconomyView,
    /// The Segredos panel (Pavio M6 B).
    pub secrets: crate::secrets_ui::SecretsView,
    /// The Moradores panel (Pavio V3).
    pub residents: crate::residents_ui::ResidentsView,
    pub trama: crate::trama_ui::TramaView,
    /// The debugger, the REPL and the test runner (S12).
    pub debug: crate::debug_ui::DebugUi,
    /// The Build output's filter, selection and folds (SH2).
    pub build_ui: crate::build_ui::BuildUi,
    /// The Export panel's choices (S14).
    pub export_ui: crate::export_ui::ExportUi,
    /// What the bridge knows of each hosted document (S6): the document view shows it.
    pub hosted: std::collections::HashMap<String, crate::hosted::HostedInfo>,
    /// Files that changed on disk (from outside, or saved by the Studio) that the Edit World may
    /// have loaded: the bridge asks the asset server to read them again (S6).
    pub reload_assets: Vec<String>,
    /// How many undos and redos were done: a script editor that is built again after one puts its
    /// caret at the end of the text; after any other rebuild, where it was.
    pub undone: u64,
    /// The History panel and the recovery sheet (S10).
    pub hist: crate::history_ui::HistoryUi,
    /// The Marketplace panel (K1).
    pub market: crate::market_ui::MarketUi,
    /// A ping asked for: the lists play it (I9).
    pub ping: Option<crate::ping::PingReq>,
    /// The Welcome screen and the tour (S17).
    pub welcome: crate::welcome::Welcome,
}

impl Studio {
    /// A Studio with no project, reading the recents from `config_dir`.
    pub fn new(config_dir: Option<PathBuf>, wake: Waker) -> Self {
        let (recents, warning) = match &config_dir {
            Some(dir) => Recents::load(dir),
            None => (Recents::default(), None),
        };
        if let Some(w) = warning {
            warn!("recent projects not read: {w}");
        }
        Self {
            session: None,
            recents,
            welcome: crate::welcome::Welcome::load(config_dir.as_deref()),
            config_dir,
            wake,
            notice: None,
            prompts: VecDeque::new(),
            after: None,
            view: DocView::default(),
            // Start at 1: a region is built when its counter differs from the one it was built at.
            revs: Revs {
                hub: 1,
                bar: 1,
                doc: 1,
                prompts: 1,
                pages: 1,
                tour: 1,
            },
            deferred: HashSet::new(),
            target_dir: None,
            browser: Default::default(),
            dialogs: DialogBackend::native(),
            dialog: None,
            opening: None,
            scene: Default::default(),
            data: Default::default(),
            ui: Default::default(),
            input: Default::default(),
            ext_menu: Vec::new(),
            ext_open_as: Vec::new(),
            scripts: Default::default(),
            viewport: Default::default(),
            play_view: Default::default(),
            profiler: Default::default(),
            sound: Default::default(),
            economy: Default::default(),
            secrets: Default::default(),
            residents: Default::default(),
            trama: Default::default(),
            build_ui: Default::default(),
            export_ui: Default::default(),
            debug: Default::default(),
            hosted: Default::default(),
            reload_assets: Vec::new(),
            undone: 0,
            hist: Default::default(),
            market: Default::default(),
            ping: None,
        }
    }

    /// Whether the hub is waiting for something (a dialog or a project opening): Open… and New…
    /// are off meanwhile.
    pub fn busy(&self) -> bool {
        self.dialog.is_some() || self.opening.is_some()
    }

    /// The open project.
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    /// Whether a project is open.
    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }

    /// Marks every region as changed (a project opened or closed).
    pub fn bump_all(&mut self) {
        self.revs.hub += 1;
        self.revs.bar += 1;
        self.revs.doc += 1;
        self.revs.prompts += 1;
        self.revs.pages += 1;
    }

    /// Notes that a project was opened and saves the recents (a failure to save is logged).
    pub fn remember(&mut self, root: &Path, name: &str) {
        self.recents.touch(root, name, config::now());
        if let Some(dir) = &self.config_dir
            && let Err(e) = self.recents.save(dir)
        {
            warn!("recent projects not saved: {e}");
        }
        self.revs.hub += 1;
    }

    /// Forgets a project from the recents (it is gone from the disk).
    pub fn forget(&mut self, root: &Path) {
        self.recents.forget(root);
        if let Some(dir) = &self.config_dir {
            let _ = self.recents.save(dir);
        }
        self.revs.hub += 1;
    }

    /// Whether any open document needs saving.
    pub fn any_unsaved(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.docs().any_dirty())
    }

    /// The window title.
    pub fn window_title(&self) -> String {
        match &self.session {
            Some(s) => {
                let t = s.docs().window_title(s.name());
                if self.welcome.sample.is_some() {
                    format!("{t} \u{b7} sample")
                } else {
                    t
                }
            }
            None => "Prism Studio".to_string(),
        }
    }

    /// Queues a prompt unless the same one is already waiting.
    pub fn ask(&mut self, p: Prompt) {
        if !self.prompts.contains(&p) {
            self.prompts.push_back(p);
            self.revs.prompts += 1;
        }
    }
}

/// How an external-change prompt was answered, for the commands.
pub fn resolution_of(a: Answer) -> Option<Resolution> {
    match a {
        Answer::KeepMine => Some(Resolution::KeepMine),
        Answer::TakeTheirs => Some(Resolution::TakeTheirs),
        Answer::Later => Some(Resolution::Later),
        _ => None,
    }
}
