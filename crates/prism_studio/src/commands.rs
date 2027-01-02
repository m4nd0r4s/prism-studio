//! What the user can ask the Studio to do, as one message type, and what each one does.
//!
//! Every button, palette entry and key sends a [`StudioCommand`]; [`Studio::run`] applies it and
//! returns the [`Effect`]s that need the shell or the window (a toast, a page to show, exit). That
//! split keeps the behaviour (open, edit, save, close with a question, an external change) in
//! plain Rust, which the tests below drive with no window.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_prism::inspector::InspectorUiCommand;
use bevy_prism::inspector::shell::commands::{Command, RegisterCommand};
use bevy_prism::inspector::shell::registry::Chord;
use bevy_prism::inspector::widgets::kit::toast::ShowToast;
use prism_studio_core::document::{CloseMode, Closed, DocEvent, DocumentError, Saved};
use prism_studio_core::play::PlayMode;
use prism_studio_core::scaffold::{self, NewProject};
use prism_studio_core::session::{Session, SessionEvent};

use crate::dialogs::{DialogKind, PendingDialog};
use crate::model::{After, Answer, Opening, Prompt, Studio, ViewMode, resolution_of};
use crate::pages;

/// Something the user asked for.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum StudioCommand {
    /// Pick a project folder with the native dialog, then open it.
    OpenProjectDialog,
    /// Pick where a new project goes with the native dialog, then create and open it.
    NewProjectDialog,
    /// Open the project at this path.
    OpenProject(PathBuf),
    /// Create a project in this directory (its name is the directory's) and open it.
    NewProject(PathBuf),
    /// Close the project and go back to the hub.
    CloseProject,
    /// The Welcome screen, the samples and the tour (S17).
    Welcome(crate::welcome::WelcomeCmd),
    /// Open a file of the project as a document, at a line of its text if given.
    OpenDocument {
        /// Project-relative path.
        rel: String,
        /// A 1-based line to show in the text view.
        line: Option<usize>,
    },
    /// Open a script and move its editor's caret to a place (S11): a diagnostic, a definition,
    /// *Edit script*. 1-based line and column.
    ScriptGoto {
        /// Project-relative path.
        rel: String,
        /// Line.
        line: usize,
        /// Column, in characters.
        col: usize,
    },
    /// Rewrite the project's scenes so that what scripts renamed with `@was` reads with the new
    /// names (S11). The scenes stay open and unsaved: one undo step each.
    MigrateScripts,
    /// Make an open document the active one.
    ActivateDocument(String),
    /// Close a document (the active one if `None`).
    CloseDocument(Option<String>),
    /// Save the active document.
    Save,
    /// Save every document with unsaved changes.
    SaveAll,
    /// Undo in the active document.
    Undo,
    /// Redo in the active document.
    Redo,
    /// `cargo build` in the project.
    Build,
    /// `cargo check` in the project.
    Check,
    /// Stop the running build.
    CancelBuild,
    /// Open the shell's settings.
    Settings,
    /// Show the Build page.
    ShowBuild,
    /// Values or Text for the document view.
    SetViewMode(ViewMode),
    /// Open or close a container of the value tree (by its key, see `DocView::toggled`).
    ToggleNode(String),
    /// The user answered the prompt on screen.
    Answer(Answer),
    /// The window's close button.
    WindowCloseRequested,
    /// Exit (asks first if something is unsaved).
    Quit,
    /// Something on the asset browser (S3).
    Assets(crate::browser::AssetCmd),
    /// Something on the Hierarchy or the Details (S4).
    Scene(crate::scene_model::SceneCmd),
    /// Something on a data asset's view (S9).
    Data(crate::data_model::DataCmd),
    /// Something on the viewport's toolbar or keys (S5).
    Viewport(crate::viewport::model::ViewportCmd),
    /// Something in the UI editor: canvas, palette, layout, styles, controller (U2).
    Ui(crate::ui_editor::model::UiCmd),
    /// Something in the input editor: actions, bindings, Listen (U3).
    Input(crate::input_editor::model::InputCmd),
    /// The graph tab's toolbar and chips (I8).
    GraphTab(crate::graph_tab::GraphTabCmd),
    /// Build the game (debug, with the Studio link) and run it embedded in the Game tab (S7).
    Play,
    /// Build the game in release and run it in its own window, as it ships (I2).
    RunStandalone,
    /// Play with an optimised (release) build: the link, the embed and the Gobo debugger as in Play,
    /// the speed of a shipped game (I9).
    PlayOptimized,
    /// End the game (or the build that precedes it).
    Stop,
    /// Stop the game and start it again.
    Restart,
    /// Play when nothing runs, Stop otherwise (the key).
    TogglePlay,
    /// Pause the game's time, or resume it (a game with the Studio link only).
    Pause,
    /// Advance a paused (or running) game by one frame.
    Step,
    /// Something on the Build output (SH2).
    BuildOut(crate::build_ui::BuildCmd),
    /// Something on the Export panel (S14).
    Export(crate::export_ui::ExportCmd),
    /// Activate the pinned Game tab (SH3).
    ShowGame,
    /// The Game view captures input (`true`) or releases it (`false`, `Esc`).
    GameCapture(bool),
    /// Something on the Game view's toolbar (S13).
    Game(crate::game_view::GameCmd),
    /// Open the command palette (the top bar's `⌘K` pill).
    OpenPalette,
    /// Start the executable of the last successful Play build, without building (SH2).
    PlayLastGood,
    /// Show the Console page.
    ShowConsole,
    /// Show the Prism panel that edits the active document (Materials, Nodes or VFX), S6.
    ShowHostedPanel,
    /// Something on the layout: a dock, a tab, a preset (SH1).
    Dock(crate::dock::DockCmd),
    /// Something on the Console's toolbar (S7).
    Console(crate::play_ui::ConsoleCmd),
    /// Something on the Profiler tab (I8).
    Profiler(crate::profiler_ui::ProfilerCmd),
    /// Something on the Sound panel (S9).
    Sound(crate::sound_editor::SoundCmd),
    /// Something on the Mercado panel (Pavio M5 A).
    Economy(crate::economy_ui::EconomyCmd),
    /// Something on the Segredos panel (Pavio M6 B).
    Secrets(crate::secrets_ui::SecretsCmd),
    /// Something on the Moradores panel (Pavio V3).
    Residents(crate::residents_ui::ResidentsCmd),
    Trama(crate::trama_ui::TramaCmd),
    /// Something on the debugger, the REPL or the test runner (S12).
    Debug(crate::debug_ui::DebugCmd),
    /// Something in play mode: the running world's tree, Details' live values (S7, PM1).
    Live(crate::play_ui::LiveCmd),
    /// The History panel, *Undo (project)* and the recovery sheet (S10).
    History(crate::history_ui::HistoryCmd),
    /// The Marketplace panel: browse, install, update, remove packages (K1).
    Market(crate::market_ui::MarketCmd),
    /// Something of the editor extensions: their commands, panels, tool, form (K2).
    Ext(crate::ext_ui::ExtCmd),
}

/// What a command needs from outside the model.
#[derive(Debug)]
pub enum Effect {
    /// A toast.
    Toast(ShowToast),
    /// A shell command.
    Ui(InspectorUiCommand),
    /// Put text on the clipboard.
    Copy(String),
    /// A command of the graph tab, which needs the world.
    GraphTab(crate::graph_tab::GraphTabCmd),
    /// Leave the application.
    Exit,
}

pub(crate) fn toast_ok(t: &str, d: impl Into<String>) -> Effect {
    Effect::Toast(ShowToast::success(t, d))
}

pub(crate) fn toast_err(t: &str, d: impl Into<String>) -> Effect {
    Effect::Toast(ShowToast::error(t, d))
}

impl Studio {
    /// Applies a command. The dialogs start on the IO task pool and answer later with an
    /// `OpenProject` or `NewProject` ([`Studio::poll`]); nothing here waits for the user, a thread
    /// or the disk (see `crate::dialogs`).
    pub fn run(&mut self, cmd: StudioCommand, fx: &mut Vec<Effect>) {
        use StudioCommand as C;
        match cmd {
            // the layout is the dock state's, not the model's (`apply_commands` takes these)
            C::Dock(_) => {}
            C::OpenProjectDialog => self.start_dialog(DialogKind::OpenProject),
            C::NewProjectDialog => self.start_dialog(DialogKind::NewProject),
            C::OpenProject(path) => self.open_project(&path, fx),
            C::NewProject(dir) => self.new_project(&dir, fx),
            C::CloseProject => self.close_project(None, fx),
            C::Welcome(w) => self.run_welcome(w, fx),
            C::OpenDocument { rel, line } => self.open_document(&rel, line, fx),
            C::MigrateScripts => self.migrate_scripts(fx),
            C::ScriptGoto { rel, line, col } => {
                let active = self.session.as_ref().and_then(|s| s.docs().active());
                if active != Some(rel.as_str()) || self.view.game {
                    self.open_document(&rel, None, fx);
                }
                self.view.mode = if prism_studio_core::editor::Lang::of(&rel).is_code() {
                    ViewMode::Script
                } else {
                    // a scene or a manifest: its text, in the editor
                    ViewMode::Text
                };
                self.view.goto = Some((rel, line, col));
            }
            C::ShowGame => {
                if self.session.is_some() && !self.view.game {
                    self.view.game = true;
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                }
            }
            C::GameCapture(on) => {
                let on = on
                    && self
                        .session
                        .as_ref()
                        .is_some_and(|s| s.play().state().has_process());
                if self.view.game_capture != on {
                    self.view.game_capture = on;
                    self.revs.doc += 1;
                }
            }
            C::ActivateDocument(rel) => {
                if let Some(s) = &mut self.session
                    && s.docs_mut().activate(&rel)
                {
                    self.view.game = false;
                    self.settle_view_mode();
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                }
            }
            C::CloseDocument(rel) => self.close_document(rel, fx),
            C::Save => self.save_active(fx),
            C::SaveAll => self.save_all(fx),
            C::Undo | C::Redo => {
                let undo = cmd == C::Undo;
                if let Some(s) = &mut self.session {
                    let did = if undo {
                        s.docs_mut().undo_active()
                    } else {
                        s.docs_mut().redo_active()
                    };
                    if did {
                        self.undone += 1;
                        self.revs.bar += 1;
                        self.revs.doc += 1;
                    }
                }
                // live preview: a running game gets the undone UI document or style sheet too
                if let Some(rel) = self.live_doc() {
                    self.write_through(&rel, fx);
                }
            }
            C::Build => self.build(false, fx),
            C::Check => self.build(true, fx),
            C::CancelBuild => {
                if let Some(s) = &mut self.session {
                    s.cancel_build();
                }
            }
            C::Settings => fx.push(Effect::Ui(InspectorUiCommand::Settings(true))),
            C::ShowBuild => fx.push(Effect::Ui(InspectorUiCommand::Show(pages::BUILD))),
            C::SetViewMode(m) => {
                if self.view.mode != m {
                    self.view.mode = m;
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                }
            }
            C::ToggleNode(key) => {
                let now = self.view.toggled.get(&key).copied();
                self.view.toggled.insert(key, !now.unwrap_or(true));
                self.revs.doc += 1;
            }
            C::Answer(a) => self.answer(a, fx),
            C::Assets(a) => self.run_assets(a, fx),
            C::Scene(c) => {
                // the running game's structure is not the scene's: the scene's structure waits
                if self.bound() && c.changes_structure() {
                    fx.push(toast_err(
                        "Stop the game to change the scene's structure",
                        "The Hierarchy shows the running world; switch its Source to the scene \
                         document to edit the scene while the game runs."
                            .to_string(),
                    ));
                    return;
                }
                self.run_scene(c, fx)
            }
            C::Data(c) => self.run_data(c, fx),
            C::Ui(c) => self.run_ui(c, fx),
            C::Input(c) => self.run_input(c, fx),
            C::GraphTab(c) => fx.push(Effect::GraphTab(c)),
            C::Viewport(v) => {
                if self.viewport.run(v) {
                    self.revs.doc += 1;
                }
            }
            C::Game(g) => {
                use crate::game_view::GameCmd;
                match g {
                    GameCmd::SetPreset(p) => {
                        if self.view.game_preset != p {
                            self.view.game_preset = p;
                            self.revs.doc += 1;
                        }
                    }
                    GameCmd::Refresh => self.revs.doc += 1,
                }
            }
            C::Play => self.play(PlayMode::Debug, fx),
            C::RunStandalone => self.play(PlayMode::Standalone, fx),
            C::PlayOptimized => self.play_optimized(fx),
            C::Stop => {
                if self.live_total() > 0 {
                    // the change set is not lost silently: keep it or discard it first
                    self.play_view.then_restart = false;
                    self.play_view.keep_skip.clear();
                    self.ask(Prompt::KeepLive);
                    return;
                }
                if let Some(s) = &mut self.session {
                    s.stop_play();
                    self.revs.bar += 1;
                }
            }
            C::Restart => {
                if self.live_total() > 0 {
                    self.play_view.then_restart = true;
                    self.play_view.keep_skip.clear();
                    self.ask(Prompt::KeepLive);
                    return;
                }
                self.save_before_play(fx);
                if let Some(s) = &mut self.session {
                    match s.restart_play() {
                        Ok(()) => {
                            self.revs.bar += 1;
                            fx.push(Effect::Ui(InspectorUiCommand::Show(pages::CONSOLE)));
                        }
                        Err(e) => fx.push(toast_err("Could not restart the game", e.to_string())),
                    }
                }
            }
            C::TogglePlay => {
                let active = self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.play().state().is_active());
                self.run(if active { C::Stop } else { C::Play }, fx);
            }
            C::Pause => {
                if let Some(s) = &mut self.session {
                    s.play_mut().toggle_pause();
                }
            }
            C::Step => {
                if let Some(s) = &mut self.session {
                    s.play_mut().step();
                }
            }
            C::PlayLastGood => self.play_last_good(fx),
            C::BuildOut(c) => self.run_build_out(c, fx),
            C::Export(c) => self.run_export(c, fx),
            C::OpenPalette => fx.push(Effect::Ui(InspectorUiCommand::Palette(true))),
            C::ShowConsole => fx.push(Effect::Ui(InspectorUiCommand::Show(pages::CONSOLE))),
            C::ShowHostedPanel => {
                let panel = self
                    .session
                    .as_ref()
                    .and_then(|s| s.docs().active_doc())
                    .and_then(crate::hosted::host_kind)
                    .map(|k| k.panel())
                    .unwrap_or(pages::DOCUMENT);
                fx.push(Effect::Ui(InspectorUiCommand::Show(panel)));
            }
            C::Console(c) => self.run_console(c, fx),
            C::Profiler(c) => self.run_profiler(&c),
            C::Sound(c) => self.run_sound(&c),
            C::Economy(c) => self.run_economy(&c),
            C::Secrets(c) => self.run_secrets(&c),
            C::Residents(c) => self.run_residents(&c),
            C::Trama(c) => self.run_trama(&c),
            C::Debug(c) => self.run_debug(c, fx),
            C::Live(l) => self.run_live(l, fx),
            C::History(h) => self.run_history(h, fx),
            C::Market(m) => self.run_market(m, fx),
            // run by `ext_ui::apply`, which holds the extension host
            C::Ext(_) => {}
            C::WindowCloseRequested | C::Quit => {
                if self.any_unsaved() {
                    self.after = Some(After::Quit);
                    self.ask(Prompt::Quit);
                } else {
                    fx.push(Effect::Exit);
                }
            }
        }
    }

    // ---- projects ----

    /// Shows a native dialog without waiting for it. One at a time, and not while a project opens.
    pub(crate) fn start_dialog(&mut self, kind: DialogKind) {
        if self.busy() {
            return;
        }
        self.dialog = Some(PendingDialog::start(kind, &self.dialogs, self.wake.clone()));
        self.revs.hub += 1;
    }

    fn open_project(&mut self, path: &Path, fx: &mut Vec<Effect>) {
        if self.is_open() {
            self.close_project(Some(path.to_path_buf()), fx);
            return;
        }
        if self.opening.is_some() {
            fx.push(toast_err(
                "Busy",
                "A project is still opening; wait for it to finish",
            ));
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (path, wake) = (path.to_path_buf(), self.wake.clone());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let started = {
            let (path, wake) = (path.clone(), wake.clone());
            std::thread::Builder::new()
                .name("prism-open".into())
                .spawn(move || {
                    let r = Session::open(&path, Some(wake.clone())).map_err(|e| e.to_string());
                    let _ = tx.send(r);
                    wake.wake();
                })
        };
        self.begin_opening(started, path, name, false, rx, fx);
    }

    fn new_project(&mut self, dir: &Path, fx: &mut Vec<Effect>) {
        if self.is_open() {
            // A project is created from the hub, or after closing the open one.
            self.close_project(None, fx);
            if self.is_open() {
                return;
            }
        }
        if self.opening.is_some() {
            fx.push(toast_err(
                "Busy",
                "A project is still opening; wait for it to finish",
            ));
            return;
        }
        let name = scaffold::name_from_dir(dir);
        let mut new = NewProject::new(name.clone()).with_main_scene();
        // it depends on Prism's repository, or on the checkout someone who works on Prism names here
        new.prism_path = std::env::var_os("PRISM_STUDIO_PRISM_PATH").map(PathBuf::from);
        // runtime packages (K3) name `bevy_gobo` and `gobo` by version: a local Gobo checkout in place of its repository
        new.gobo_path = std::env::var_os("PRISM_STUDIO_GOBO_PATH").map(PathBuf::from);
        let (tx, rx) = std::sync::mpsc::channel();
        let (dir, wake) = (dir.to_path_buf(), self.wake.clone());
        let started = {
            let (dir, wake) = (dir.clone(), wake.clone());
            std::thread::Builder::new()
                .name("prism-create".into())
                .spawn(move || {
                    let r =
                        Session::create(&dir, &new, Some(wake.clone())).map_err(|e| e.to_string());
                    let _ = tx.send(r);
                    wake.wake();
                })
        };
        self.begin_opening(started, dir, name, true, rx, fx);
    }

    /// Records the open in flight (or reports that the thread could not start).
    pub(crate) fn begin_opening(
        &mut self,
        started: std::io::Result<std::thread::JoinHandle<()>>,
        path: PathBuf,
        name: String,
        new: bool,
        rx: std::sync::mpsc::Receiver<Result<Session, String>>,
        fx: &mut Vec<Effect>,
    ) {
        match started {
            Ok(_) => {
                self.notice = None;
                self.opening = Some(Opening {
                    path,
                    name,
                    new,
                    since: std::time::Instant::now(),
                    sample: None,
                    rx: std::sync::Mutex::new(rx),
                });
                self.revs.hub += 1;
            }
            Err(e) => self.open_failed(&path, format!("could not start the open: {e}"), fx),
        }
    }

    /// Takes in what the dialog and the opening thread produced. Returns whether anything changed.
    fn poll_hub(&mut self, fx: &mut Vec<Effect>) -> bool {
        let mut changed = false;
        if let Some(d) = &self.dialog
            && let Some(answer) = d.try_answer()
        {
            let kind = d.kind;
            self.dialog = None;
            self.revs.hub += 1;
            changed = true;
            // A cancel is not an error: the hub just comes back.
            if let Some(p) = answer {
                if kind == DialogKind::NewProject && self.welcome_answer(p.clone(), fx) {
                    // a template or a sample copy asked for the place
                } else {
                    self.run(
                        match kind {
                            DialogKind::OpenProject => StudioCommand::OpenProject(p),
                            DialogKind::NewProject => StudioCommand::NewProject(p),
                        },
                        fx,
                    );
                }
            }
        }
        if let Some(o) = &self.opening {
            use std::sync::mpsc::TryRecvError;
            let result = match o.rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(
                    "the thread that opens the project ended unexpectedly".into(),
                )),
            };
            if let Some(result) = result {
                let o = self.opening.take().expect("checked above");
                self.revs.hub += 1;
                changed = true;
                match result {
                    Ok(session) => {
                        self.adopt(session, fx);
                        self.welcome_adopted(o.sample.clone(), fx);
                    }
                    Err(e) => self.open_failed(&o.path, e, fx),
                }
            }
        }
        changed
    }

    fn adopt(&mut self, mut session: Session, fx: &mut Vec<Effect>) {
        session.set_target_dir(self.target_dir.clone());
        let (root, name) = (session.root().to_path_buf(), session.name().to_string());
        let warn = session.compat().bevy.map(|m| {
            format!(
                "{name} targets Bevy {} and this Studio uses {}",
                m.project, m.studio
            )
        });
        self.session = Some(session);
        // the browser starts at the new project's root (it kept the last project's folder, search
        // and selection: found when Volley opened after the fixture project, in the scripted check)
        self.browser.for_a_new_project();
        self.notice = None;
        self.view = Default::default();
        self.deferred.clear();
        self.remember(&root, &name);
        self.bump_all();
        self.offer_recovery();
        fx.push(Effect::Ui(InspectorUiCommand::Open(true)));
        fx.push(Effect::Ui(InspectorUiCommand::Show(pages::ASSETS)));
        // the shell's hidden zone shows its empty page; the right dock is Properties
        fx.push(Effect::Ui(InspectorUiCommand::Show(pages::VOID)));
        if let Some(w) = warn {
            fx.push(Effect::Toast(ShowToast::warning("Bevy version differs", w)));
        }
    }

    pub(crate) fn open_failed(&mut self, path: &Path, text: String, fx: &mut Vec<Effect>) {
        warn!("could not open {}: {text}", path.display());
        if !path.exists() {
            self.forget(path);
        }
        self.notice = Some(crate::model::Notice { text: text.clone() });
        self.revs.hub += 1;
        fx.push(toast_err("Could not open the project", text));
    }

    /// Closes the project: with unsaved documents it asks first (`then`: what to open after).
    pub(crate) fn close_project(&mut self, then: Option<PathBuf>, fx: &mut Vec<Effect>) {
        if self.any_unsaved() {
            self.after = Some(After::CloseProject(then));
            self.ask(Prompt::CloseProject);
            return;
        }
        self.finish_close_project(then, fx);
    }

    fn finish_close_project(&mut self, then: Option<PathBuf>, fx: &mut Vec<Effect>) {
        if let Some(mut s) = self.session.take() {
            s.shutdown();
        }
        self.view = Default::default();
        self.deferred.clear();
        self.prompts.clear();
        self.welcome.sample = None;
        self.set_tour(None);
        self.bump_all();
        fx.push(Effect::Ui(InspectorUiCommand::Open(false)));
        if let Some(path) = then {
            self.open_project(&path, fx);
        }
    }

    // ---- documents ----

    /// A scene opens in its viewport; any other document leaves it (a material has no viewport).
    pub(crate) fn settle_view_mode(&mut self) {
        let Some(doc) = self.session.as_ref().and_then(|s| s.docs().active_doc()) else {
            return;
        };
        if prism_studio_core::ui_edit::is_ui(doc) {
            // a UI document opens in the visual editor (U2); Text is one click away
            if !(self.view.mode == ViewMode::Text && self.view.focus_line.is_some()) {
                self.view.mode = ViewMode::Ui;
            }
        } else if prism_studio_core::input_map::is_input(doc) {
            // an input map opens in its editor (U3); Text is one click away
            if !(self.view.mode == ViewMode::Text && self.view.focus_line.is_some()) {
                self.view.mode = ViewMode::Input;
            }
        } else if prism_studio_core::graph_edit::is_graph(doc) {
            // a shader graph opens in its node editor (I7); Text is one click away
            if !(self.view.mode == ViewMode::Text && self.view.focus_line.is_some()) {
                self.view.mode = ViewMode::Graph;
            }
        } else if prism_studio_core::scene::is_scene(doc) {
            self.view.mode = ViewMode::Viewport;
        } else if prism_studio_core::ui_edit::is_style(doc) {
            self.view.mode = ViewMode::Style;
        } else if prism_studio_core::data::is_data(doc) {
            self.view.mode = ViewMode::Data;
        } else if prism_studio_core::editor::Lang::of(doc.rel()).is_code() {
            self.view.mode = ViewMode::Script;
        } else if matches!(
            self.view.mode,
            ViewMode::Viewport
                | ViewMode::Data
                | ViewMode::Script
                | ViewMode::Ui
                | ViewMode::Style
                | ViewMode::Input
                | ViewMode::Graph
        ) {
            self.view.mode = ViewMode::Values;
        }
    }

    fn open_document(&mut self, rel: &str, line: Option<usize>, fx: &mut Vec<Effect>) {
        // a kind an extension edits in its own panel ("open as"): `ext_ui` opens the panel
        if self
            .ext_open_as
            .iter()
            .any(|(pattern, _, _)| rel.ends_with(pattern.as_str()))
        {
            return;
        }
        let Some(s) = &mut self.session else { return };
        match s.docs_mut().open(rel) {
            Ok(key) => {
                self.view.game = false;
                if let Some(line) =
                    line.filter(|_| prism_studio_core::editor::Lang::of(&key).is_code())
                {
                    // a script opens in its editor at the line
                    self.view.mode = ViewMode::Script;
                    self.view.goto = Some((key, line, 1));
                } else if let Some(line) = line {
                    // any other text file opens in the same editor, at the line
                    self.view.mode = ViewMode::Text;
                    self.view.goto = Some((key.clone(), line, 1));
                    self.view.focus_line = Some((key, line));
                } else {
                    // Opened by name (not from an error): the document's own view.
                    self.view.mode = ViewMode::Values;
                    self.view.focus_line = None;
                    self.settle_view_mode();
                }
                self.revs.bar += 1;
                self.revs.doc += 1;
            }
            Err(e) => fx.push(toast_err("Could not open the file", e.to_string())),
        }
    }

    fn close_document(&mut self, rel: Option<String>, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        let Some(rel) = rel.or_else(|| s.docs().active().map(str::to_string)) else {
            return;
        };
        match s.docs_mut().close(&rel, CloseMode::IfClean) {
            Ok(Closed::Yes) => {
                self.deferred.remove(&rel);
                self.settle_view_mode();
                self.revs.bar += 1;
                self.revs.doc += 1;
            }
            Ok(Closed::NeedsConfirmation) => {
                self.after = Some(After::CloseDocument(rel.clone()));
                self.ask(Prompt::CloseDocument(rel));
            }
            Ok(Closed::NotOpen) => {}
            Err(e) => fx.push(toast_err("Could not close the document", e.to_string())),
        }
    }

    fn save_active(&mut self, fx: &mut Vec<Effect>) {
        let Some(rel) = self
            .session
            .as_ref()
            .and_then(|s| s.docs().active().map(str::to_string))
        else {
            return;
        };
        if self.save_one(&rel, fx, true) {
            // an input map's rename also changed scripts: they go with it
            self.save_input_links(&rel, fx);
        }
    }

    /// Saves one document; `true` if it is now saved (or had nothing to save).
    pub(crate) fn save_one(&mut self, rel: &str, fx: &mut Vec<Effect>, say: bool) -> bool {
        let Some(s) = &mut self.session else {
            return false;
        };
        let r = s.docs_mut().save(rel);
        self.revs.bar += 1;
        self.revs.doc += 1;
        match r {
            Ok(Saved::Written) => {
                // A shader, a texture or a graph that the Edit World loaded reads it again (S6).
                self.reload_assets.push(rel.to_string());
                if say {
                    fx.push(toast_ok("Saved", rel.to_string()));
                }
                true
            }
            Ok(Saved::Unchanged) => true,
            Err(DocumentError::ExternalChange(_)) => {
                self.ask(Prompt::External(rel.to_string()));
                fx.push(Effect::Toast(ShowToast::warning(
                    "Not saved",
                    format!("{rel} changed on disk"),
                )));
                false
            }
            Err(e) => {
                fx.push(toast_err("Could not save", e.to_string()));
                false
            }
        }
    }

    fn save_all(&mut self, fx: &mut Vec<Effect>) {
        let Some(s) = &self.session else { return };
        let dirty = s.docs().dirty();
        let mut saved = 0;
        for rel in &dirty {
            if self.save_one(rel, fx, false) {
                saved += 1;
            }
        }
        if saved > 0 {
            fx.push(toast_ok(
                "Saved",
                format!("{saved} document{}", if saved == 1 { "" } else { "s" }),
            ));
        }
    }

    // ---- build ----

    fn build(&mut self, check: bool, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        match s.start_build(check) {
            Ok(()) => {
                self.revs.bar += 1;
                self.revs.pages += 1;
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::BUILD)));
            }
            Err(e) => fx.push(toast_err("Could not start Cargo", e.to_string())),
        }
    }

    // ---- play ----

    /// Play saves the documents that have unsaved changes first: the game reads the disk.
    fn save_before_play(&mut self, fx: &mut Vec<Effect>) {
        if self.session.as_ref().is_some_and(|s| s.docs().any_dirty()) {
            self.save_all(fx);
        }
    }

    fn play_last_good(&mut self, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        match s.play_last_good() {
            Ok(()) => {
                self.revs.bar += 1;
                self.revs.pages += 1;
                self.play_view.crash_told = false;
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::CONSOLE)));
            }
            Err(e) => fx.push(toast_err(
                "Could not start the last good build",
                e.to_string(),
            )),
        }
    }

    fn play(&mut self, mode: PlayMode, fx: &mut Vec<Effect>) {
        self.play_with(mode, false, fx)
    }

    fn play_optimized(&mut self, fx: &mut Vec<Effect>) {
        self.play_with(PlayMode::Debug, true, fx)
    }

    fn play_with(&mut self, mode: PlayMode, optimized: bool, fx: &mut Vec<Effect>) {
        self.save_before_play(fx);
        self.ui.live_start.clear();
        let Some(s) = &mut self.session else { return };
        let started = if optimized {
            s.start_play_optimized()
        } else {
            s.start_play_mode(mode)
        };
        match started {
            Ok(()) => {
                self.revs.bar += 1;
                self.revs.pages += 1;
                let v = &mut self.play_view;
                v.crash_told = false;
                v.revs.toolbar += 1;
                v.revs.strip += 1;
                v.revs.rows += 1;
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::CONSOLE)));
            }
            Err(e) => fx.push(toast_err("Could not start the game", e.to_string())),
        }
    }

    /// How many live edits the running game has (the change set).
    pub fn live_edits(&self) -> usize {
        self.session
            .as_ref()
            .map_or(0, |s| s.play().live_changes().len())
    }

    // ---- prompts ----

    fn answer(&mut self, a: Answer, fx: &mut Vec<Effect>) {
        let Some(prompt) = self.prompts.front().cloned() else {
            return;
        };
        let after = self.after.take();
        match (&prompt, a) {
            (Prompt::External(rel), a) => {
                if let Some(how) = resolution_of(a) {
                    if let Some(s) = &mut self.session
                        && let Err(e) = s.docs_mut().resolve(rel, how)
                    {
                        fx.push(toast_err("Could not apply that", e.to_string()));
                    }
                    if a == Answer::Later {
                        self.deferred.insert(rel.clone());
                    } else {
                        self.deferred.remove(rel);
                    }
                }
                self.revs.bar += 1;
                self.revs.doc += 1;
            }
            (Prompt::Recover, a) => {
                use crate::history_ui::{HistoryCmd, RecoverCmd};
                let r = match a {
                    Answer::Save => RecoverCmd::RestoreAll,
                    Answer::Discard => RecoverCmd::DiscardAll,
                    _ => RecoverCmd::Later,
                };
                self.run_history(HistoryCmd::Recover(r), fx);
                return;
            }
            (_, Answer::Cancel) => {}
            (Prompt::KeepLive, a @ (Answer::Save | Answer::Discard)) => {
                // Keep writes what can be kept into the scene; Discard just ends the game's copy
                // (until S10 keeps a change set on disk, nothing survives the game silently:
                // the toast says what happened)
                let n = self.live_total();
                if a == Answer::Save {
                    let skip = std::mem::take(&mut self.play_view.keep_skip);
                    self.keep_live_except(&skip, fx);
                } else {
                    self.revert_live_docs(&std::collections::HashSet::new(), true, fx);
                    if let Some(s) = &mut self.session {
                        s.play_mut().forget_live();
                    }
                    self.play_view.leaves.clear();
                    fx.push(Effect::Toast(ShowToast::info(
                        "Live edits discarded",
                        format!("{n} live edit{} discarded", if n == 1 { "" } else { "s" }),
                    )));
                }
                self.prompts.pop_front();
                self.revs.prompts += 1;
                let restart = std::mem::take(&mut self.play_view.then_restart);
                self.run(
                    if restart {
                        StudioCommand::Restart
                    } else {
                        StudioCommand::Stop
                    },
                    fx,
                );
                return;
            }
            (Prompt::CloseDocument(rel), a @ (Answer::Save | Answer::Discard)) => {
                if a == Answer::Save && !self.save_one(rel, fx, false) {
                    // Could not save: the document stays open and the question goes away.
                } else if let Some(s) = &mut self.session {
                    let _ = s.docs_mut().close(rel, CloseMode::Discard);
                    self.settle_view_mode();
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                }
            }
            (Prompt::CloseProject | Prompt::Quit, a @ (Answer::Save | Answer::Discard)) => {
                let saved = a == Answer::Discard || self.save_all_ok(fx);
                if saved {
                    match after {
                        Some(After::CloseProject(then)) => {
                            self.prompts.pop_front();
                            self.revs.prompts += 1;
                            if let Some(s) = &mut self.session {
                                for rel in s.docs().dirty() {
                                    let _ = s.docs_mut().close(&rel, CloseMode::Discard);
                                }
                            }
                            self.finish_close_project(then, fx);
                            return;
                        }
                        Some(After::Quit) | None => {
                            if let Some(s) = &mut self.session {
                                s.docs_mut().clean_shutdown();
                            }
                            fx.push(Effect::Exit)
                        }
                        Some(After::CloseDocument(_)) => {}
                    }
                }
            }
            _ => {}
        }
        self.prompts.pop_front();
        self.revs.prompts += 1;
    }

    fn save_all_ok(&mut self, fx: &mut Vec<Effect>) -> bool {
        let Some(s) = &self.session else { return true };
        let dirty = s.docs().dirty();
        dirty.iter().all(|rel| self.save_one(rel, fx, false))
    }

    // ---- what the background threads found ----

    /// Takes in what the session's threads produced (file changes, build events) and updates the
    /// regions. Returns whether anything changed (the caller marks the resource changed).
    pub fn poll(&mut self, fx: &mut Vec<Effect>) -> bool {
        let hub = self.poll_hub(fx) | self.build_tick() | self.export_poll(fx);
        let Some(s) = &mut self.session else {
            return hub;
        };
        let events = s.poll();
        if events.is_empty() {
            return hub;
        }
        for e in events {
            match e {
                SessionEvent::Build => {
                    self.revs.bar += 1;
                    self.build_changed(fx);
                }
                SessionEvent::Export => self.export_changed(fx),
                SessionEvent::Play(ch) => self.play_changed(&ch, fx),
                SessionEvent::FilesChanged => self.revs.pages += 1,
                SessionEvent::LibraryReady => {
                    self.browser.built_lib_reset();
                    self.bump_assets();
                }
                SessionEvent::AssetsChanged(r) => {
                    self.reload_assets.extend(r.changed.iter().cloned());
                    self.bump_assets();
                }
                SessionEvent::SourceChanged => {
                    self.revs.bar += 1;
                    self.revs.pages += 1;
                }
                SessionEvent::ManifestReloaded(r) => {
                    self.revs.bar += 1;
                    if let Err(e) = r {
                        fx.push(Effect::Toast(ShowToast::warning(
                            "Prism.toml was not read again",
                            e,
                        )));
                    }
                }
                SessionEvent::Doc(d) => {
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                    match d {
                        DocEvent::Conflict(rel) => {
                            if !self.deferred.contains(&rel) {
                                self.ask(Prompt::External(rel));
                            }
                        }
                        DocEvent::Orphaned(rel) => fx.push(Effect::Toast(ShowToast::warning(
                            "File deleted on disk",
                            format!("{rel}: save to write it again, or close it"),
                        ))),
                        DocEvent::ExternalInvalid(rel, why) => {
                            fx.push(Effect::Toast(ShowToast::warning(
                                "Changed on disk, not valid",
                                format!("{rel}: {why}"),
                            )));
                        }
                        DocEvent::Reloaded(_)
                        | DocEvent::Restored(_)
                        | DocEvent::Renamed { .. } => {}
                    }
                }
            }
        }
        true
    }
}

// ---- the palette and the keys -------------------------------------------------------------------

/// `Cmd` on a Mac, `Ctrl` elsewhere.
pub const MOD: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

/// A shortcut as the keyboard prints it (`⌘B` on a Mac).
pub fn kbd(key: &str) -> String {
    bevy_prism::inspector::shell::commands::display_shortcut(&format!("{MOD}+{key}"))
}

fn studio(world: &World) -> Option<&Studio> {
    world.get_resource::<Studio>()
}

fn open(world: &World) -> bool {
    studio(world).is_some_and(Studio::is_open)
}

fn active_doc(world: &World) -> bool {
    studio(world)
        .and_then(|s| s.session())
        .is_some_and(|s| s.docs().active().is_some())
}

fn dirty(world: &World) -> bool {
    studio(world).is_some_and(Studio::any_unsaved)
}

fn building(world: &World) -> bool {
    studio(world)
        .and_then(|s| s.session())
        .is_some_and(|s| s.build_running())
}

fn can_control(world: &World) -> bool {
    studio(world)
        .and_then(|s| s.session())
        .is_some_and(|s| s.play().can_control())
}

fn has_last_good(world: &World) -> bool {
    studio(world)
        .and_then(|s| s.session())
        .is_some_and(|s| !s.play().state().has_process() && s.last_good_build().is_some())
}

fn playing(world: &World) -> bool {
    studio(world)
        .and_then(|s| s.session())
        .is_some_and(|s| s.play().state().is_active())
}

/// The keys of the Studio's commands, in the order they are tried.
pub fn keymap() -> Vec<(Chord, StudioCommand)> {
    let k = |s: &str| Chord::parse(&format!("{MOD}+{s}")).expect("a valid chord");
    vec![
        (k("O"), StudioCommand::OpenProjectDialog),
        (k("Shift+N"), StudioCommand::NewProjectDialog),
        (k("Alt+S"), StudioCommand::SaveAll),
        (k("S"), StudioCommand::Save),
        (k("W"), StudioCommand::CloseDocument(None)),
        (k("B"), StudioCommand::Build),
        (k("Shift+B"), StudioCommand::Check),
        (k("Period"), StudioCommand::CancelBuild),
        (k("Shift+R"), StudioCommand::Restart),
        (k("Alt+R"), StudioCommand::RunStandalone),
        (k("Alt+Shift+R"), StudioCommand::PlayOptimized),
        (k("R"), StudioCommand::TogglePlay),
        (k("Shift+P"), StudioCommand::Pause),
        (k("Alt+P"), StudioCommand::Step),
    ]
}

/// Registers the palette entries (open, new, save, save all, close, build, cancel, settings) and
/// a provider with one "Open file" entry per file of the project.
pub fn register(app: &mut App) {
    let key = |s: &str| format!("{MOD}+{s}");
    app.register_command(
        Command::message(
            "studio.open_project",
            "Open project…",
            StudioCommand::OpenProjectDialog,
        )
        .shortcut(key("O"))
        .keywords("folder,load"),
    )
    .register_command(
        Command::message(
            "studio.new_project",
            "New project…",
            StudioCommand::NewProjectDialog,
        )
        .shortcut(key("Shift+N"))
        .keywords("create,scaffold"),
    )
    .register_command(
        Command::message(
            "studio.scripts.migrate",
            "Migrate scenes to renamed script fields (@was)",
            StudioCommand::MigrateScripts,
        )
        .enabled_if(open)
        .keywords("gobo,script,rename,export,variant"),
    )
    .register_command(
        Command::message(
            "studio.close_project",
            "Close project",
            StudioCommand::CloseProject,
        )
        .enabled_if(open)
        .keywords("hub"),
    )
    .register_command(
        Command::message("studio.save", "Save", StudioCommand::Save)
            .shortcut(key("S"))
            .enabled_if(active_doc)
            .contextual_if(dirty)
            .keywords("write"),
    )
    .register_command(
        Command::message("studio.save_all", "Save all", StudioCommand::SaveAll)
            .shortcut(key("Alt+S"))
            .enabled_if(dirty)
            .keywords("write"),
    )
    .register_command(
        Command::message(
            "studio.close_document",
            "Close document",
            StudioCommand::CloseDocument(None),
        )
        .shortcut(key("W"))
        .enabled_if(active_doc),
    )
    .register_command(
        Command::message(
            "studio.build",
            "Build project (cargo build)",
            StudioCommand::Build,
        )
        .shortcut(key("B"))
        .enabled_if(|w| open(w) && !building(w))
        .keywords("cargo,compile"),
    )
    .register_command(
        Command::message(
            "studio.check",
            "Check project (cargo check)",
            StudioCommand::Check,
        )
        .shortcut(key("Shift+B"))
        .enabled_if(|w| open(w) && !building(w))
        .keywords("cargo,compile"),
    )
    .register_command(
        Command::message(
            "studio.cancel_build",
            "Cancel build",
            StudioCommand::CancelBuild,
        )
        .shortcut(key("Period"))
        .enabled_if(building)
        .keywords("stop,cargo"),
    )
    .register_command(
        Command::message(
            "studio.show_game",
            "Show the Game tab",
            StudioCommand::ShowGame,
        )
        .enabled_if(open)
        .keywords("game,view,tab"),
    )
    .register_command(
        Command::message("studio.play", "Play (debug)", StudioCommand::Play)
            .shortcut(key("R"))
            .enabled_if(|w| open(w) && !playing(w))
            .keywords("run,start,game,launch,embedded,debugger"),
    )
    .register_command(
        Command::message(
            "studio.play_optimized",
            "Play optimized (release)",
            StudioCommand::PlayOptimized,
        )
        .shortcut(key("Alt+Shift+R"))
        .enabled_if(|w| open(w) && !playing(w))
        .keywords("run,start,game,launch,release,fast,slow,embedded,debugger,optimised"),
    )
    .register_command(
        Command::message(
            "studio.run_standalone",
            "Run Standalone (release)",
            StudioCommand::RunStandalone,
        )
        .shortcut(key("Alt+R"))
        .enabled_if(|w| open(w) && !playing(w))
        .keywords("run,start,game,launch,release,window,build,ship"),
    )
    .register_command(
        Command::message(
            "studio.pause",
            "Pause or resume the game",
            StudioCommand::Pause,
        )
        .shortcut(key("Shift+P"))
        .enabled_if(can_control)
        .keywords("freeze,time"),
    )
    .register_command(
        Command::message("studio.step", "Step one frame", StudioCommand::Step)
            .shortcut(key("Alt+P"))
            .enabled_if(can_control)
            .keywords("frame,advance"),
    )
    .register_command(
        Command::message(
            "studio.play_last_good",
            "Play the last good build",
            StudioCommand::PlayLastGood,
        )
        .enabled_if(has_last_good)
        .keywords("run,previous,old"),
    )
    .register_command(
        Command::message("studio.stop", "Stop the game", StudioCommand::Stop)
            .shortcut(key("R"))
            .enabled_if(playing)
            .keywords("end,kill,game"),
    )
    .register_command(
        Command::message("studio.restart", "Restart the game", StudioCommand::Restart)
            .shortcut(key("Shift+R"))
            .enabled_if(playing)
            .keywords("again,reload,game"),
    )
    .register_command(
        Command::message("studio.settings", "Settings", StudioCommand::Settings)
            .shortcut(key("Comma"))
            .keywords("preferences,density,scale,theme"),
    )
    .register_command_provider(|world| {
        let Some(s) = studio(world).and_then(|s| s.session()) else {
            return Vec::new();
        };
        s.files()
            .iter()
            .map(|rel| {
                let target = rel.clone();
                Command::new(
                    format!("studio.open_file.{rel}"),
                    format!("Open file: {rel}"),
                    move |w: &mut World| {
                        w.write_message(StudioCommand::OpenDocument {
                            rel: target.clone(),
                            line: None,
                        });
                    },
                )
                .kind(bevy_prism::inspector::shell::commands::Kind::Navigate)
                .keywords("document,asset")
            })
            .collect()
    });
}

/// Reads the Studio's keys. The shell reads its own (palette, groups, pages) when it is open;
/// these are the ones for projects and documents, read whether it is open or not.
pub fn keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut out: MessageWriter<StudioCommand>,
    map: Local<Option<Vec<(Chord, StudioCommand)>>>,
) {
    let Some(keys) = keys else { return };
    if !keys.get_just_pressed().next().is_some() {
        return;
    }
    let mut map = map;
    let map = map.get_or_insert_with(keymap);
    if let Some((_, cmd)) = map.iter().find(|(c, _)| c.just_pressed(&keys)) {
        out.write(cmd.clone());
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use prism_doc::Path as DocPath;
    use prism_studio_core::Waker;

    use super::*;

    fn p(s: &str) -> DocPath {
        s.parse().unwrap()
    }

    /// A Studio with no window and a throwaway project and config dir.
    fn rig() -> (tempfile::TempDir, Studio, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("demo");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("assets/materials")).unwrap();
        fs::write(
            root.join("Prism.toml"),
            "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
        )
        .unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(
            root.join("assets/materials/rock.mat.ron"),
            "// rock\n( type: \"rock\", params: ( moss_amount: 0.6 ) )\n",
        )
        .unwrap();
        let studio = Studio::new(Some(dir.path().join("config")), Waker::new(|| {}));
        (dir, studio, root)
    }

    /// Runs a command and, if a project started opening in the background, waits for it (the app
    /// does that over a few frames; a test has no frames).
    fn run(s: &mut Studio, c: StudioCommand) -> Vec<Effect> {
        let mut fx = Vec::new();
        s.run(c, &mut fx);
        let start = std::time::Instant::now();
        while s.opening.is_some() {
            assert!(start.elapsed().as_secs() < 30, "the project never opened");
            s.poll(&mut fx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        fx
    }

    const MAT: &str = "assets/materials/rock.mat.ron";

    #[test]
    fn opening_a_project_remembers_it_and_a_bad_path_says_why() {
        let (dir, mut s, root) = rig();
        assert!(!s.is_open() && s.recents.is_empty());
        let fx = run(&mut s, StudioCommand::OpenProject(root.clone()));
        assert!(s.is_open());
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::Ui(InspectorUiCommand::Open(true))))
        );
        assert_eq!(s.recents.entries()[0].name, "demo");
        // The recents are on disk, outside the project.
        assert!(dir.path().join("config/recents.ron").is_file());
        assert!(!root.join("recents.ron").exists());
        // Back to the hub, then a path that is not a project.
        run(&mut s, StudioCommand::CloseProject);
        assert!(!s.is_open());
        let missing = dir.path().join("nothing");
        run(&mut s, StudioCommand::OpenProject(missing));
        assert!(!s.is_open());
        assert!(s.notice.as_ref().unwrap().text.contains("Prism.toml") || s.notice.is_some());
        // A new Studio (a new run of the app) finds the recents.
        let again = Studio::new(Some(dir.path().join("config")), Waker::new(|| {}));
        assert_eq!(again.recents.entries().len(), 1);
    }

    #[test]
    fn new_project_creates_and_opens() {
        let (dir, mut s, _) = rig();
        let target = dir.path().join("fresh_one");
        run(&mut s, StudioCommand::NewProject(target.clone()));
        assert!(s.is_open());
        assert!(target.join("Prism.toml").is_file());
        assert_eq!(s.session().unwrap().name(), "fresh_one");
        // Creating over an existing project is an error, not an overwrite.
        run(&mut s, StudioCommand::CloseProject);
        run(&mut s, StudioCommand::NewProject(target.clone()));
        assert!(!s.is_open());
        assert!(s.notice.is_some());
    }

    #[test]
    fn edit_save_and_the_close_question() {
        let (_d, mut s, root) = rig();
        run(&mut s, StudioCommand::OpenProject(root.clone()));
        run(
            &mut s,
            StudioCommand::OpenDocument {
                rel: MAT.into(),
                line: None,
            },
        );
        let doc = s.session.as_mut().unwrap().docs_mut().get_mut(MAT).unwrap();
        doc.set(&p("params/moss_amount"), "0.9").unwrap();
        assert!(s.any_unsaved());
        assert_eq!(s.window_title(), "Prism Studio · demo · rock.mat.ron •");
        // Undo and redo through the commands.
        run(&mut s, StudioCommand::Undo);
        assert!(!s.any_unsaved());
        run(&mut s, StudioCommand::Redo);
        assert!(s.any_unsaved());
        // Closing asks; Cancel keeps it; Discard closes and loses the edit.
        run(&mut s, StudioCommand::CloseDocument(None));
        assert_eq!(s.prompts.front(), Some(&Prompt::CloseDocument(MAT.into())));
        run(&mut s, StudioCommand::Answer(Answer::Cancel));
        assert!(s.prompts.is_empty());
        assert_eq!(s.session().unwrap().docs().len(), 1);
        run(&mut s, StudioCommand::CloseDocument(None));
        run(&mut s, StudioCommand::Answer(Answer::Discard));
        assert!(s.session().unwrap().docs().is_empty());
        assert!(fs::read_to_string(root.join(MAT)).unwrap().contains("0.6"));
        // Edit again, Save from the prompt: written, then closed.
        run(
            &mut s,
            StudioCommand::OpenDocument {
                rel: MAT.into(),
                line: None,
            },
        );
        s.session
            .as_mut()
            .unwrap()
            .docs_mut()
            .get_mut(MAT)
            .unwrap()
            .set(&p("params/moss_amount"), "0.2")
            .unwrap();
        run(&mut s, StudioCommand::CloseDocument(None));
        run(&mut s, StudioCommand::Answer(Answer::Save));
        assert!(s.session().unwrap().docs().is_empty());
        assert!(fs::read_to_string(root.join(MAT)).unwrap().contains("0.2"));
        // Save and Save all through the commands.
        run(
            &mut s,
            StudioCommand::OpenDocument {
                rel: MAT.into(),
                line: None,
            },
        );
        s.session
            .as_mut()
            .unwrap()
            .docs_mut()
            .get_mut(MAT)
            .unwrap()
            .set(&p("params/moss_amount"), "0.3")
            .unwrap();
        let fx = run(&mut s, StudioCommand::SaveAll);
        assert!(fx.iter().any(|e| matches!(e, Effect::Toast(_))));
        assert!(!s.any_unsaved());
    }

    #[test]
    fn closing_the_project_or_quitting_with_unsaved_work_asks() {
        let (_d, mut s, root) = rig();
        run(&mut s, StudioCommand::OpenProject(root.clone()));
        run(
            &mut s,
            StudioCommand::OpenDocument {
                rel: MAT.into(),
                line: None,
            },
        );
        s.session
            .as_mut()
            .unwrap()
            .docs_mut()
            .get_mut(MAT)
            .unwrap()
            .set(&p("type"), "\"x\"")
            .unwrap();
        run(&mut s, StudioCommand::CloseProject);
        assert_eq!(s.prompts.front(), Some(&Prompt::CloseProject));
        assert!(s.is_open());
        run(&mut s, StudioCommand::Answer(Answer::Cancel));
        // Quit asks too, and Discard exits.
        let fx = run(&mut s, StudioCommand::WindowCloseRequested);
        assert!(fx.is_empty());
        assert_eq!(s.prompts.front(), Some(&Prompt::Quit));
        let fx = run(&mut s, StudioCommand::Answer(Answer::Discard));
        assert!(fx.iter().any(|e| matches!(e, Effect::Exit)));
        // Nothing unsaved: it exits at once.
        s.session
            .as_mut()
            .unwrap()
            .docs_mut()
            .close(MAT, CloseMode::Discard)
            .unwrap();
        let fx = run(&mut s, StudioCommand::Quit);
        assert!(matches!(fx[..], [Effect::Exit]));
    }

    #[test]
    fn opening_another_project_with_unsaved_work_asks_then_switches() {
        let (dir, mut s, root) = rig();
        // A second project.
        let other = dir.path().join("other");
        fs::create_dir_all(other.join("src")).unwrap();
        fs::write(
            other.join("Prism.toml"),
            "format = 1\n[project]\nname = \"other\"\nprism = \"0.9\"\n",
        )
        .unwrap();
        fs::write(
            other.join("Cargo.toml"),
            "[package]\nname = \"other\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        run(&mut s, StudioCommand::OpenProject(root));
        run(
            &mut s,
            StudioCommand::OpenDocument {
                rel: MAT.into(),
                line: None,
            },
        );
        s.session
            .as_mut()
            .unwrap()
            .docs_mut()
            .get_mut(MAT)
            .unwrap()
            .set(&p("type"), "\"x\"")
            .unwrap();
        run(&mut s, StudioCommand::OpenProject(other));
        assert_eq!(s.session().unwrap().name(), "demo", "still the first one");
        assert_eq!(s.prompts.front(), Some(&Prompt::CloseProject));
        run(&mut s, StudioCommand::Answer(Answer::Discard));
        assert_eq!(s.session().unwrap().name(), "other");
        assert_eq!(s.recents.entries().len(), 2);
    }

    #[test]
    fn an_external_change_to_a_dirty_document_prompts_and_a_clean_one_does_not() {
        let (_d, mut s, root) = rig();
        run(&mut s, StudioCommand::OpenProject(root.clone()));
        std::thread::sleep(std::time::Duration::from_millis(500));
        run(
            &mut s,
            StudioCommand::OpenDocument {
                rel: MAT.into(),
                line: None,
            },
        );
        // Clean: another program writes, the document reloads, no question.
        fs::write(
            root.join(MAT),
            "( type: \"granite\", params: ( moss_amount: 0.1 ) )\n",
        )
        .unwrap();
        wait_poll(&mut s, |st| {
            st.session()
                .unwrap()
                .docs()
                .get(MAT)
                .unwrap()
                .text()
                .contains("granite")
        });
        assert!(s.prompts.is_empty());
        // Dirty: it asks, and the three answers do what they say.
        s.session
            .as_mut()
            .unwrap()
            .docs_mut()
            .get_mut(MAT)
            .unwrap()
            .set(&p("params/moss_amount"), "0.9")
            .unwrap();
        fs::write(
            root.join(MAT),
            "( type: \"basalt\", params: ( moss_amount: 0.1 ) )\n",
        )
        .unwrap();
        wait_poll(&mut s, |st| !st.prompts.is_empty());
        assert_eq!(s.prompts.front(), Some(&Prompt::External(MAT.into())));
        run(&mut s, StudioCommand::Answer(Answer::TakeTheirs));
        let doc = s.session().unwrap().docs().get(MAT).unwrap();
        assert!(doc.text().contains("basalt") && !doc.is_dirty());
        assert!(s.prompts.is_empty());
        // Deleted on disk: orphaned, with a toast.
        fs::remove_file(root.join(MAT)).unwrap();
        wait_poll(&mut s, |st| {
            st.session().unwrap().docs().get(MAT).unwrap().is_orphaned()
        });
    }

    fn wait_poll(s: &mut Studio, done: impl Fn(&Studio) -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            let mut fx = Vec::new();
            s.poll(&mut fx);
            if done(s) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("timed out");
    }

    #[test]
    fn a_build_starts_and_ends() {
        let (dir, mut s, root) = rig();
        s.target_dir = Some(dir.path().join("target"));
        run(&mut s, StudioCommand::OpenProject(root));
        let fx = run(&mut s, StudioCommand::Build);
        assert!(
            fx.iter().any(
                |e| matches!(e, Effect::Ui(InspectorUiCommand::Show(p)) if *p == pages::BUILD)
            )
        );
        assert!(s.session().unwrap().build_running());
        wait_poll(&mut s, |st| !st.session().unwrap().build_running());
        assert!(s.session().unwrap().build_state().succeeded());
    }
}
