//! The Export panel (S14, docs/export.md): a settings form for `[export]` in `Prism.toml`, the
//! check, the assets that ship, the builds made so far, and a sticky footer with progress,
//! **Cancel**, **Reveal in Finder**, **Run build** and **Export**. The export runs on a
//! background thread owned by the session (`Session::start_export`); this module is the
//! commands, the form and the toast.
//!
//! ```text
//!  Platform   this computer, Android or the web; for a phone: how it is held, the tools it needs
//!  Identity   name, bundle id, version, build number (+ Bump), author, copyright
//!  Icon       preview, a PNG or an ICNS, Generate .icns
//!  Metadata   description, category, minimum macOS
//!  Build      profile, features, strip symbols, zip
//!  Assets     what ships and what was dropped (expands to the list)
//!  Output     the folder and the builds in it
//!  ──────────────────────────────────────────────
//!  status · progress         Cancel  Reveal  Run  [Export]
//! ```
//!
//! **Editing.** Every field is a Properties-style row (label, a dot and a reset arrow when the
//! key is in `Prism.toml`, the error under it). What you type is a *draft*: it is checked on
//! every keystroke (`prism_studio_core::export::fields::check`, the same rules as the CLI) and
//! written to `Prism.toml` when the field loses the focus or on `Enter`, as one step of the
//! project's undo stack. A draft with an error is kept and shown, never written. Switches,
//! dropdowns, the pickers and Bump write at once.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use bevy::asset::RenderAssetUsages;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::{FocusedInput, InputFocus};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::IoTaskPool;
use bevy::text::EditableText;
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::InspectorUiCommand;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::notes::spawn_notes_field;
use bevy_prism::inspector::widgets::kit::toast::{ShowToast, ToastAction};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, EnumSpec, FieldError, KitField, ResetValue, RowInit, spawn_empty_state,
    spawn_enum_field, spawn_property_row, spawn_toggle_field,
};
use prism_studio_core::Waker;
use prism_studio_core::check::Severity;
use prism_studio_core::export::fields::{self, CATEGORIES, Check, Field};
use prism_studio_core::export::{
    self, ExportOptions, ExportOutcome, LogLevel, Stage, builds, human_bytes,
};
use prism_studio_core::kind::KindRegistry;

use crate::commands::{Effect, StudioCommand, toast_err};
use crate::model::Studio;
use crate::pages;
use crate::ui;

// ---- what the panel remembers ---------------------------------------------------------------------

/// What a file or folder picker is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    /// A PNG or an ICNS for the app icon.
    Icon,
    /// The folder the exports go to.
    Out,
}

type PickFuture = Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>>;
type Ask = dyn Fn(Pick, PathBuf) -> PickFuture + Send + Sync;

/// How a picker is shown: the operating system's dialog, or a fake in the scripted check. Called
/// on the IO task pool, inside the task (see `dialogs.rs` for why).
#[derive(Clone)]
pub struct PickBackend(Arc<Ask>);

impl PickBackend {
    pub fn native() -> Self {
        Self::new(|kind, start| {
            Box::pin(async move {
                let d = rfd::AsyncFileDialog::new().set_directory(start);
                let h = match kind {
                    Pick::Icon => {
                        d.set_title("Choose the app icon (a PNG or an ICNS)")
                            .add_filter("Icon", &["png", "icns"])
                            .pick_file()
                            .await
                    }
                    Pick::Out => d.set_title("Choose the output folder").pick_folder().await,
                };
                h.map(|h| h.path().to_path_buf())
            })
        })
    }

    pub fn new(f: impl Fn(Pick, PathBuf) -> PickFuture + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }
}

struct PendingPick {
    kind: Pick,
    rx: Mutex<Receiver<Option<PathBuf>>>,
}

/// What you typed in a field, and what it was before.
#[derive(Clone, Debug)]
pub struct Draft {
    pub text: String,
    /// What the field showed when it was built (the manifest's value, or the default).
    pub baseline: String,
    pub check: Check,
}

/// What the assets stage would do, from a dry check on a thread.
#[derive(Clone, Debug, Default)]
pub struct PlanData {
    key: u64,
    pub kept: usize,
    pub kept_bytes: u64,
    pub by_kind: Vec<(String, usize, u64)>,
    pub dropped: Vec<export::Item>,
    pub dropped_bytes: u64,
    pub scripts: (usize, u64),
    pub problems: Vec<(Severity, String)>,
}

enum PlanSlot {
    Idle,
    Running(u64, Mutex<Receiver<PlanData>>),
}

/// What the panel remembers.
pub struct ExportUi {
    /// The last export's result was announced.
    told: bool,
    /// The last Reveal or Run (what the scripted check reads: it never opens Finder).
    pub last_opened: Option<(Opened, PathBuf)>,
    /// Sections folded shut.
    closed: HashSet<&'static str>,
    /// The list of dropped assets is open.
    pub dropped_open: bool,
    /// Everything typed and not yet written.
    pub drafts: HashMap<Field, Draft>,
    plan: Option<Arc<PlanData>>,
    plan_slot: PlanSlot,
    pub picker: PickBackend,
    picking: Option<PendingPick>,
    /// The phone that is being given the app: its name, or why not.
    installing: Option<Mutex<Receiver<Result<String, String>>>>,
    /// The icon picture shown: (the file and its stamp, the picture).
    icon_pic: Option<(String, Handle<Image>)>,
}

impl Default for ExportUi {
    fn default() -> Self {
        Self {
            told: true,
            last_opened: None,
            closed: HashSet::new(),
            dropped_open: false,
            drafts: HashMap::new(),
            plan: None,
            plan_slot: PlanSlot::Idle,
            picker: PickBackend::native(),
            picking: None,
            installing: None,
            icon_pic: None,
        }
    }
}

impl std::fmt::Debug for ExportUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportUi")
            .field("drafts", &self.drafts.len())
            .finish()
    }
}

impl ExportUi {
    /// The assets plan the panel shows, when the thread has finished one.
    pub fn plan(&self) -> Option<&PlanData> {
        self.plan.as_deref()
    }

    /// How many typed texts are refused (the fields in red).
    pub fn invalid(&self) -> usize {
        self.drafts.values().filter(|d| !d.check.ok()).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Reveal,
    Run,
}

/// Something on the Export panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportCmd {
    /// Show the panel.
    Show,
    /// Write a field to `Prism.toml` (an empty text removes the key: the default). One undo step.
    Set(Field, String),
    /// Write every typed draft that passes its check (the focus left a field, or `Enter`).
    Commit,
    /// Pick a build profile (writes `[export] target`).
    Target(String),
    Zip(bool),
    /// Add one to the build number after every export.
    Bump(bool),
    Prune(bool),
    Strip(bool),
    /// Add one to the build number now.
    BumpBuild,
    /// Open the file or folder dialog.
    Pick(Pick),
    /// Make `<icon>.icns` from the PNG.
    GenerateIcns,
    /// Fold or unfold a section.
    Section(&'static str),
    /// Show or hide the list of dropped assets.
    ToggleDropped,
    /// Check the assets again.
    Refresh,
    /// Check and export.
    Start,
    /// Stop the export and remove the partial bundle.
    Cancel,
    /// Show the bundle (or the zip) in Finder.
    Reveal,
    /// Show a build of the Output list (or the folder) in Finder.
    RevealBuild(PathBuf),
    /// Open the exported app.
    Run,
    /// Put the exported app on the connected phone and start it.
    Install,
    /// Open `Prism.toml` (the profiles and `[export]` live there).
    EditManifest,
}

// ---- the commands -----------------------------------------------------------------------------------

impl Studio {
    /// The profile the panel exports.
    pub fn export_target(&self) -> String {
        self.session()
            .map(|s| export::default_target(s.project().manifest()))
            .unwrap_or_else(|| "release".into())
    }

    pub fn export_running(&self) -> bool {
        self.session().is_some_and(|s| s.export_running())
    }

    /// What the form shows for a field: the manifest's text, or the default the export would use.
    pub fn export_shown(&self, f: &Field) -> String {
        let Some(s) = self.session() else {
            return String::new();
        };
        let written = fields::read(s.project(), f);
        if !written.is_empty() {
            return written;
        }
        let Some(st) = export_settings(s.project()) else {
            return String::new();
        };
        match f {
            Field::Title => st.title,
            Field::Identifier => st.identifier,
            Field::Version => st.version,
            Field::Build => st.build.to_string(),
            Field::MinMacos => st.min_macos,
            Field::Icon => st
                .icon
                .map(|p| fields::project_path(s.project(), &p))
                .unwrap_or_default(),
            Field::Out => {
                let p = export::default_out(s.project(), &self.export_target());
                fields::project_path(s.project(), &p)
            }
            Field::Target => self.export_target(),
            Field::Orientation => fields::ORIENTATIONS[0].0.into(),
            _ => String::new(),
        }
    }

    /// A switch of the form (`[export] strip`, `zip`, `prune`, `auto_bump`).
    pub fn export_flag(&self, f: &Field) -> bool {
        let Some(s) = self.session() else {
            return false;
        };
        let e = &s.project().manifest().export;
        match f {
            Field::Strip => e.strip.unwrap_or(true),
            Field::Zip => e.zip.unwrap_or(false),
            Field::Prune => e.prune.unwrap_or(true),
            Field::AutoBump => e.auto_bump.unwrap_or(false),
            _ => false,
        }
    }

    /// Writes edits of the form as one project undo step. `Err` says why nothing was written.
    pub fn export_write(
        &mut self,
        edits: Vec<(Field, String)>,
        fx: &mut Vec<Effect>,
    ) -> Result<bool, String> {
        let Some(s) = &mut self.session else {
            return Ok(false);
        };
        let names: Vec<&str> = edits.iter().map(|(f, _)| f.label()).collect();
        let label = format!("Export: {}", names.join(", "));
        match s.set_export_fields(&label, &edits) {
            Ok(wrote) => {
                for (f, _) in &edits {
                    self.export_ui.drafts.remove(f);
                }
                if wrote {
                    self.revs.pages += 1;
                    self.revs.bar += 1;
                }
                Ok(wrote)
            }
            Err(e) => {
                fx.push(toast_err("Not saved", e.clone()));
                Err(e)
            }
        }
    }

    /// Writes the typed drafts that pass their checks.
    fn export_commit(&mut self, fx: &mut Vec<Effect>) {
        let edits: Vec<(Field, String)> = self
            .export_ui
            .drafts
            .iter()
            .filter(|(_, d)| d.check.ok() && d.text.trim() != d.baseline.trim())
            .map(|(f, d)| (f.clone(), d.text.trim().to_string()))
            .collect();
        if edits.is_empty() {
            // nothing differs: the drafts that equal what is shown are done
            self.export_ui
                .drafts
                .retain(|_, d| d.text.trim() != d.baseline.trim());
            return;
        }
        let _ = self.export_write(edits, fx);
    }

    pub fn run_export(&mut self, c: ExportCmd, fx: &mut Vec<Effect>) {
        match c {
            ExportCmd::Show => {
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
                self.export_plan(false);
            }
            ExportCmd::Set(f, text) => {
                let _ = self.export_write(vec![(f, text)], fx);
            }
            ExportCmd::Commit => self.export_commit(fx),
            ExportCmd::Target(t) => {
                let _ = self.export_write(vec![(Field::Target, t)], fx);
            }
            ExportCmd::Zip(b) => {
                let _ = self.export_write(vec![(Field::Zip, b.to_string())], fx);
            }
            ExportCmd::Bump(b) => {
                let _ = self.export_write(vec![(Field::AutoBump, b.to_string())], fx);
            }
            ExportCmd::Prune(b) => {
                let _ = self.export_write(vec![(Field::Prune, b.to_string())], fx);
                self.export_plan(false);
            }
            ExportCmd::Strip(b) => {
                let _ = self.export_write(vec![(Field::Strip, b.to_string())], fx);
            }
            ExportCmd::BumpBuild => {
                let n: u32 = self.export_shown(&Field::Build).parse().unwrap_or(0);
                let _ = self.export_write(vec![(Field::Build, (n + 1).to_string())], fx);
            }
            ExportCmd::Pick(kind) => self.export_pick(kind, fx),
            ExportCmd::GenerateIcns => {
                let icon = self.export_shown(&Field::Icon);
                let Some(s) = &self.session else { return };
                match fields::generate_icns(s.project(), &icon) {
                    Ok(path) => {
                        let _ = self.export_write(vec![(Field::Icon, path)], fx);
                        fx.push(Effect::Toast(ShowToast::success(
                            "Made the .icns",
                            "From the PNG, ten sizes up to 1024 px; the icon is the .icns now.",
                        )));
                    }
                    Err(e) => fx.push(toast_err("No .icns made", e)),
                }
            }
            ExportCmd::Section(id) => {
                if !self.export_ui.closed.remove(id) {
                    self.export_ui.closed.insert(id);
                }
                self.revs.pages += 1;
            }
            ExportCmd::ToggleDropped => {
                self.export_ui.dropped_open = !self.export_ui.dropped_open;
                self.revs.pages += 1;
            }
            ExportCmd::Refresh => self.export_plan(true),
            ExportCmd::Start => self.start_export(fx),
            ExportCmd::Cancel => {
                if let Some(s) = &self.session {
                    s.cancel_export();
                }
            }
            ExportCmd::Reveal => {
                if let Some(path) = self.export_artifact() {
                    self.export_ui.last_opened = Some((Opened::Reveal, path.clone()));
                    open_in_os(&["-R"], &path);
                }
            }
            ExportCmd::RevealBuild(path) => {
                self.export_ui.last_opened = Some((Opened::Reveal, path.clone()));
                if path.is_dir() && path.extension().is_none_or(|e| e != "app") {
                    open_in_os(&[], &path);
                } else {
                    open_in_os(&["-R"], &path);
                }
            }
            ExportCmd::Run => {
                if let Some(path) = self
                    .session()
                    .and_then(|s| s.export_state().output().map(|o| o.app.clone()))
                {
                    self.export_ui.last_opened = Some((Opened::Run, path.clone()));
                    open_in_os(&["-n"], &path);
                }
            }
            ExportCmd::Install => self.export_install(fx),
            ExportCmd::EditManifest => {
                self.run(
                    StudioCommand::OpenDocument {
                        rel: "Prism.toml".into(),
                        line: None,
                    },
                    fx,
                );
            }
        }
    }

    /// The platform the panel exports: `android`, `web`, or nothing for this computer.
    pub fn export_platform(&self) -> String {
        self.export_shown(&Field::Platform)
    }

    /// Gives the phone the app on a thread (it takes seconds); [`Studio::export_poll`] tells how it went.
    fn export_install(&mut self, fx: &mut Vec<Effect>) {
        if self.export_ui.installing.is_some() {
            return;
        }
        let Some(s) = self.session() else { return };
        let Some((apk, settings)) = s
            .export_state()
            .output()
            .map(|o| o.binary.clone())
            .filter(|p| p.extension().is_some_and(|e| e == "apk"))
            .zip(export_settings(s.project()))
        else {
            fx.push(toast_err("Nothing to install", "Export for Android first."));
            return;
        };
        let (tx, rx) = mpsc::channel();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let _ = tx
                .send(export::android::find_tools().and_then(|tools| {
                    export::android::install(&tools, &apk, &settings.identifier)
                }));
            wake.wake();
        });
        self.export_ui.installing = Some(Mutex::new(rx));
        self.revs.pages += 1;
    }

    /// The zip if there is one (it is what you send), else the bundle.
    fn export_artifact(&self) -> Option<PathBuf> {
        let o = self.session()?.export_state().output()?;
        Some(o.zip.clone().unwrap_or_else(|| o.app.clone()))
    }

    fn start_export(&mut self, fx: &mut Vec<Effect>) {
        self.export_commit(fx);
        let bad = self.export_ui.invalid();
        if bad > 0 {
            fx.push(toast_err(
                "Cannot export yet",
                format!(
                    "{bad} field{} to fix: they are in red in the Export panel.",
                    if bad == 1 { "" } else { "s" }
                ),
            ));
            fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
            return;
        }
        let target = self.export_target();
        let zip = self.export_flag(&Field::Zip);
        let prune = self.export_flag(&Field::Prune);
        let bump = self.export_flag(&Field::AutoBump);
        let platform = Some(self.export_platform()).filter(|p| !p.is_empty());
        let Some(s) = &mut self.session else { return };
        let current = s.project().manifest().export.build.unwrap_or(0);
        let mut o = ExportOptions::new(&target);
        o.zip = zip;
        o.prune = prune;
        o.platform = platform;
        if bump {
            o.build = Some(current + 1);
        }
        match s.start_export(o) {
            Ok(()) => {
                self.export_ui.told = false;
                self.revs.pages += 1;
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
            }
            Err(e) => fx.push(toast_err("Cannot export", e.to_string())),
        }
    }

    /// The export produced events: the panel redraws; the end is announced once.
    pub fn export_changed(&mut self, fx: &mut Vec<Effect>) {
        self.revs.pages += 1;
        self.revs.bar += 1;
        if self.export_ui.told {
            return;
        }
        let bump = self.export_flag(&Field::AutoBump);
        let Some(s) = &mut self.session else { return };
        let Some(outcome) = s.export_state().outcome.clone() else {
            return;
        };
        self.export_ui.told = true;
        match outcome {
            ExportOutcome::Success(out) => {
                if bump && let Err(e) = s.set_export_build(out.build) {
                    fx.push(toast_err("The build number was not written", e));
                }
                let phone = out.binary.extension().is_some_and(|e| e == "apk");
                let (id, button) = if phone {
                    ("studio.export.install", "Install on phone")
                } else {
                    ("studio.export.reveal", "Reveal in Finder")
                };
                fx.push(Effect::Toast(
                    ShowToast::success(
                        "Exported",
                        format!(
                            "{} {} (build {}) · {}",
                            out.report.title,
                            out.version,
                            out.build,
                            human_bytes(out.report.bundle_bytes)
                        ),
                    )
                    .action(id, button),
                ));
            }
            ExportOutcome::Blocked => {
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
                fx.push(Effect::Toast(
                    ShowToast::error(
                        "Export blocked",
                        "The check found errors; nothing was built.",
                    )
                    .action("studio.export.show", "Show"),
                ));
            }
            ExportOutcome::Failed(why) => {
                fx.push(Effect::Ui(InspectorUiCommand::Show(pages::EXPORT)));
                fx.push(Effect::Toast(
                    ShowToast::error("Export failed", why).action("studio.export.show", "Show"),
                ));
            }
            ExportOutcome::Cancelled | ExportOutcome::Planned(_) => {}
        }
    }

    // ---- the pickers ------------------------------------------------------------------------------

    fn export_pick(&mut self, kind: Pick, _fx: &mut Vec<Effect>) {
        if self.export_ui.picking.is_some() {
            return;
        }
        let Some(root) = self.session().map(|s| s.root().to_path_buf()) else {
            return;
        };
        let start = match kind {
            Pick::Icon => root.clone(),
            Pick::Out => self
                .session()
                .map(|s| export::default_out(s.project(), &self.export_target()))
                .filter(|p| p.is_dir())
                .unwrap_or_else(|| root.clone()),
        };
        let (tx, rx) = mpsc::channel();
        let ask = self.export_ui.picker.clone();
        let wake: Waker = self.wake.clone();
        IoTaskPool::get()
            .spawn(async move {
                let picked = (ask.0)(kind, start).await;
                let _ = tx.send(picked);
                wake.wake();
            })
            .detach();
        self.export_ui.picking = Some(PendingPick {
            kind,
            rx: Mutex::new(rx),
        });
    }

    /// Takes in what the picker thread and the plan thread produced. Returns whether anything
    /// changed.
    pub fn export_poll(&mut self, fx: &mut Vec<Effect>) -> bool {
        let mut changed = false;
        if let Some(p) = &self.export_ui.picking {
            let answer = match p.rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv() {
                Ok(a) => Some(a),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(None),
            };
            if let Some(a) = answer {
                let kind = p.kind;
                self.export_ui.picking = None;
                if let Some(path) = a {
                    self.export_picked(kind, &path, fx);
                }
                changed = true;
            }
        }
        if let Some(rx) = &self.export_ui.installing {
            let got = match rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("the install stopped".into())),
            };
            if let Some(r) = got {
                self.export_ui.installing = None;
                fx.push(match r {
                    Ok(phone) => Effect::Toast(ShowToast::success(
                        "Installed",
                        format!("The game started on {phone}."),
                    )),
                    Err(e) => toast_err("Not installed", e),
                });
                self.revs.pages += 1;
                changed = true;
            }
        }
        if let PlanSlot::Running(key, rx) = &self.export_ui.plan_slot {
            let got = match rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv() {
                Ok(p) => Some(Some(p)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(None),
            };
            if let Some(p) = got {
                let key = *key;
                self.export_ui.plan_slot = PlanSlot::Idle;
                if let Some(mut p) = p {
                    p.key = key;
                    self.export_ui.plan = Some(Arc::new(p));
                }
                self.revs.pages += 1;
                changed = true;
            }
        }
        changed
    }

    /// A path chosen in a dialog: an icon is copied into the project when it lives elsewhere.
    fn export_picked(&mut self, kind: Pick, path: &Path, fx: &mut Vec<Effect>) {
        let Some(s) = &self.session else { return };
        let root = s.root().to_path_buf();
        match kind {
            Pick::Out => {
                let text = fields::project_path(s.project(), path);
                let _ = self.export_write(vec![(Field::Out, text)], fx);
            }
            Pick::Icon => {
                let file = if path.starts_with(&root) {
                    path.to_path_buf()
                } else {
                    // keep the project self-contained: the icon lives in `branding/`
                    let dir = root.join("branding");
                    let to = dir.join(path.file_name().unwrap_or_default());
                    if let Err(e) = std::fs::create_dir_all(&dir)
                        .and_then(|()| std::fs::copy(path, &to).map(|_| ()))
                    {
                        fx.push(toast_err("The icon was not copied", e.to_string()));
                        return;
                    }
                    to
                };
                let text = fields::project_path(s.project(), &file);
                let c = fields::check(s.project(), &Field::Icon, &text);
                if let Some(e) = c.error {
                    fx.push(toast_err("That cannot be the icon", e));
                    return;
                }
                let _ = self.export_write(vec![(Field::Icon, text)], fx);
            }
        }
    }

    // ---- the plan ---------------------------------------------------------------------------------

    fn export_plan_key(&self) -> Option<u64> {
        let s = self.session()?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.project().manifest_doc().text().hash(&mut h);
        self.export_target().hash(&mut h);
        s.assets_revision().hash(&mut h);
        Some(h.finish())
    }

    /// Starts the dry check on a thread unless the plan on screen is of this very project state.
    pub fn export_plan(&mut self, force: bool) {
        let Some(key) = self.export_plan_key() else {
            return;
        };
        if !force
            && (self.export_ui.plan.as_ref().is_some_and(|p| p.key == key)
                || matches!(&self.export_ui.plan_slot, PlanSlot::Running(k, _) if *k == key))
        {
            return;
        }
        let Some(s) = &self.session else { return };
        let project = s.project().clone();
        let target = self.export_target();
        let prune = self.export_flag(&Field::Prune);
        let wake = self.wake.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let v = export::validate(&project, &KindRegistry::builtin(), &target, prune);
            let by_kind = v
                .plan
                .kept_by_kind()
                .into_iter()
                .map(|(k, (n, b))| (k, n, b))
                .collect();
            let _ = tx.send(PlanData {
                key: 0,
                kept: v.plan.kept.len(),
                kept_bytes: v.plan.kept_bytes(),
                by_kind,
                dropped_bytes: v.plan.dropped_bytes(),
                dropped: v.plan.dropped,
                scripts: v.scripts,
                problems: v
                    .problems
                    .iter()
                    .filter(|p| p.severity != Severity::Info)
                    .map(|p| (p.severity, p.render()))
                    .collect(),
            });
            wake.wake();
        });
        self.export_ui.plan_slot = PlanSlot::Running(key, Mutex::new(rx));
    }
}

fn export_settings(project: &prism_studio_core::Project) -> Option<export::Settings> {
    export::cargo_info(project)
        .ok()
        .map(|c| export::settings(project, &c))
}

/// `open` (macOS); on other systems the folder in the file manager.
fn open_in_os(flags: &[&str], path: &Path) {
    // the scripted check and the tests never open a window of the desktop
    if std::env::var_os("PRISM_STUDIO_CHECK").is_some() {
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .args(flags)
        .arg(path)
        .spawn();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = flags;
        let dir = if path.is_dir() {
            Some(path)
        } else {
            path.parent()
        };
        if let Some(dir) = dir {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

// ---- the panel ---------------------------------------------------------------------------------------

struct View {
    open: bool,
    running: bool,
    platform: String,
    /// What the platform lacks on this computer.
    missing: Option<String>,
    installing: bool,
    target: String,
    profiles: Vec<(String, String, Vec<String>)>,
    summary: String,
    shown: HashMap<Field, String>,
    written: HashSet<Field>,
    flags: HashMap<Field, bool>,
    icon_file: Option<PathBuf>,
    last_build: Option<u32>,
    out_dir: PathBuf,
    builds: Vec<builds::Build>,
    plan: Option<Arc<PlanData>>,
    planning: bool,
    dropped_open: bool,
    closed: HashSet<&'static str>,
    stage: Option<Stage>,
    done: Vec<Stage>,
    fraction: f32,
    problems: Vec<(Severity, String)>,
    log: Vec<(LogLevel, String)>,
    outcome: Option<ExportOutcome>,
    started: bool,
    seconds: f32,
    checks: HashMap<Field, Check>,
    now: u64,
}

fn view(studio: &Studio) -> View {
    let mut v = View {
        open: false,
        running: false,
        platform: String::new(),
        missing: None,
        installing: false,
        target: String::new(),
        profiles: Vec::new(),
        summary: String::new(),
        shown: HashMap::new(),
        written: HashSet::new(),
        flags: HashMap::new(),
        icon_file: None,
        last_build: None,
        out_dir: PathBuf::new(),
        builds: Vec::new(),
        plan: None,
        planning: false,
        dropped_open: false,
        closed: HashSet::new(),
        stage: None,
        done: Vec::new(),
        fraction: 0.0,
        problems: Vec::new(),
        log: Vec::new(),
        outcome: None,
        started: false,
        seconds: 0.0,
        checks: HashMap::new(),
        now: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    };
    let Some(s) = studio.session() else {
        return v;
    };
    let m = s.project().manifest();
    v.open = true;
    v.running = s.export_running();
    v.target = studio.export_target();
    v.platform = studio.export_platform();
    if v.platform == "android" {
        v.missing = export::android::find_tools().err();
    }
    v.installing = studio.export_ui.installing.is_some();
    v.profiles = export::profiles(m)
        .into_iter()
        .map(|p| (p.name, p.cargo_profile, p.features))
        .collect();
    let mut all = vec![
        Field::Title,
        Field::Identifier,
        Field::Version,
        Field::Build,
        Field::Author,
        Field::Copyright,
        Field::Description,
        Field::Category,
        Field::MinMacos,
        Field::Icon,
        Field::Out,
        Field::Target,
        Field::Platform,
        Field::Orientation,
    ];
    all.extend(v.profiles.iter().map(|p| Field::Features(p.0.clone())));
    for f in all {
        if !fields::read(s.project(), &f).is_empty() {
            v.written.insert(f.clone());
        }
        let shown = studio.export_shown(&f);
        // a draft that is refused stays in the field
        let text = match studio.export_ui.drafts.get(&f) {
            Some(d) if !d.check.ok() => d.text.clone(),
            _ => shown,
        };
        v.checks
            .insert(f.clone(), fields::check(s.project(), &f, &text));
        v.shown.insert(f, text);
    }
    for f in [Field::Strip, Field::Zip, Field::Prune, Field::AutoBump] {
        v.flags.insert(f.clone(), studio.export_flag(&f));
        if !fields::read(s.project(), &f).is_empty() {
            v.written.insert(f);
        }
    }
    let settings = export_settings(s.project());
    v.summary = settings
        .as_ref()
        .map(|st| {
            format!(
                "{} {} (build {}) · {} · {}",
                st.title,
                st.version,
                st.build,
                v.target,
                if v.platform.is_empty() {
                    export::host_platform()
                } else {
                    v.platform.clone()
                }
            )
        })
        .unwrap_or_default();
    v.icon_file = fields::icon_preview(s.project(), v.shown.get(&Field::Icon).map_or("", |t| t));
    v.last_build = m.export.build;
    v.out_dir = export::default_out(s.project(), &v.target);
    v.builds = builds::list(&v.out_dir);
    v.plan = studio.export_ui.plan.clone();
    v.planning = matches!(studio.export_ui.plan_slot, PlanSlot::Running(..));
    v.dropped_open = studio.export_ui.dropped_open;
    v.closed = studio.export_ui.closed.clone();
    let state = s.export_state();
    v.stage = state.stage;
    v.done = state.done.iter().map(|(st, _)| *st).collect();
    v.fraction = state.fraction();
    v.problems = if s.has_exported() {
        state
            .problems
            .iter()
            .filter(|p| p.severity != Severity::Info)
            .map(|p| (p.severity, p.render()))
            .collect()
    } else {
        v.plan
            .as_ref()
            .map(|p| p.problems.clone())
            .unwrap_or_default()
    };
    v.log = state
        .log
        .iter()
        .rev()
        .take(40)
        .rev()
        .map(|l| (l.level, l.text.clone()))
        .collect();
    v.outcome = state.outcome.clone();
    v.started = s.has_exported();
    v.seconds = state.started.elapsed().as_secs_f32();
    v
}

/// A text field of the form.
#[derive(Component)]
pub struct ExportInput {
    field: Field,
    /// The text as of the last frame.
    shown: String,
    focused: bool,
    warn: Entity,
}

#[derive(Component)]
struct ExportToggle(Field);

#[derive(Component)]
struct ExportEnum(Field, Vec<String>);

/// The Export button of the footer (the tick disables it while a field is refused).
#[derive(Component)]
struct StartButton;

/// The footer's note about refused fields.
#[derive(Component)]
struct InvalidNote;

/// The id of a widget: the kit's test id and a `Name` (the scripted check finds widgets by it).
fn tid(id: impl Into<String>) -> impl Bundle {
    let id: String = id.into();
    (ui::tid(id.clone()), Name::new(id))
}

fn caption(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: impl Into<String>) {
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        text,
    );
}

/// A paragraph that wraps (a caption under a field).
fn note(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: impl Into<String>) {
    c.spawn((
        Text::new(text),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        Node {
            padding: UiRect::new(Val::Px(28.0), Val::Px(12.0), Val::Px(0.0), Val::Px(4.0)),
            ..default()
        },
        ChildOf(parent),
    ));
}

fn action(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    (id, label, icon, kind): (&str, &str, Icon, ButtonKind),
    cmd: ExportCmd,
    enabled: bool,
) -> Entity {
    let e = ui::button(
        c,
        theme,
        parent,
        format!("studio.export.{id}"),
        label,
        Some(icon),
        None,
        kind,
        StudioCommand::Export(cmd),
        enabled,
    );
    c.entity(e).insert(Name::new(format!("studio.export.{id}")));
    e
}

/// A row of controls under a section's rows, lined up with the values.
fn controls(c: &mut Commands, parent: Entity) -> Entity {
    c.spawn((
        Node {
            padding: UiRect::new(Val::Px(28.0), Val::Px(12.0), Val::Px(2.0), Val::Px(6.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            row_gap: Val::Px(4.0),
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(parent),
    ))
    .id()
}

/// A section: a header like Properties' (a chevron, the title, a count of what is wrong), and
/// the body column when it is open.
fn section(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    v: &View,
    id: &'static str,
    title: &str,
    problems: usize,
) -> Option<Entity> {
    let open = !v.closed.contains(id);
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
        StudioCommand::Export(ExportCmd::Section(id)),
    );
    c.entity(head).insert((
        BorderColor::all(theme.color(token::BORDER_SUBTLE)),
        tid(format!("studio.export.section.{id}")),
    ));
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
        title,
    );
    if problems > 0 {
        ui::icon(c, theme, head, Icon::Error, 12.0, token::STATUS_ERROR);
        ui::label(
            c,
            theme,
            head,
            TextRole::Caption,
            token::STATUS_ERROR,
            format!("{problems} to fix"),
        );
    }
    open.then(|| {
        c.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                width: Val::Percent(100.0),
                padding: UiRect::bottom(Val::Px(8.0)),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id()
    })
}

fn problems_in(v: &View, fs: &[Field]) -> usize {
    fs.iter()
        .filter(|f| v.checks.get(*f).is_some_and(|c| !c.ok()))
        .count()
}

/// A property row with a text control. `wide` puts the control under the label.
#[allow(clippy::too_many_arguments)]
fn text_row(
    c: &mut Commands,
    theme: &PrismTheme,
    body: Entity,
    v: &View,
    f: &Field,
    wide: bool,
    lines: f32,
    doc: &str,
) {
    let id = format!("studio.export.field.{}", f.id());
    let label = match f {
        Field::Features(p) => format!("Features ({p})"),
        _ => f.label().to_string(),
    };
    let (row, slot) = spawn_property_row(
        c,
        theme,
        body,
        format!("{id}.row"),
        &label,
        Pillar::Tools,
        Some(doc),
        RowInit {
            modified: Some(v.written.contains(f)),
            wide,
            ..default()
        },
    );
    c.entity(row)
        .insert(Name::new(format!("{id}.row").to_string()));
    let text = v.shown.get(f).cloned().unwrap_or_default();
    let ctl = spawn_notes_field(c, theme, slot, id, &text, lines);
    if lines <= 1.0 {
        // one line: `Enter` writes the field, it does not split the line
        c.entity(ctl).insert(EditableText {
            visible_lines: Some(1.0),
            ..EditableText::new(&text)
        });
    }
    let warn = c
        .spawn((
            Text::new(""),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::STATUS_WARNING)),
            Node {
                display: Display::None,
                padding: UiRect::new(Val::Px(28.0), Val::Px(14.0), Val::Px(0.0), Val::Px(6.0)),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    c.entity(ctl).insert((
        KitField,
        ExportInput {
            field: f.clone(),
            shown: text,
            focused: false,
            warn,
        },
    ));
    if let Some(chk) = v.checks.get(f) {
        if let Some(e) = &chk.error {
            c.entity(ctl).insert(FieldError(e.clone()));
        }
        if let Some(w) = chk.warning.as_ref().filter(|_| chk.ok()) {
            c.entity(warn).insert((
                Text::new(w.clone()),
                Node {
                    display: Display::Flex,
                    padding: UiRect::new(Val::Px(28.0), Val::Px(14.0), Val::Px(0.0), Val::Px(6.0)),
                    ..default()
                },
            ));
        }
    }
}

fn toggle_row(c: &mut Commands, theme: &PrismTheme, body: Entity, v: &View, f: &Field, doc: &str) {
    let id = format!("studio.export.field.{}", f.id());
    let (row, slot) = spawn_property_row(
        c,
        theme,
        body,
        format!("{id}.row"),
        f.label(),
        Pillar::Tools,
        Some(doc),
        RowInit {
            modified: Some(v.written.contains(f)),
            ..default()
        },
    );
    c.entity(row)
        .insert(Name::new(format!("{id}.row").to_string()));
    let on = v.flags.get(f).copied().unwrap_or(false);
    let t = spawn_toggle_field(c, theme, slot, id, on, None, Pillar::Tools);
    c.entity(t).insert((KitField, ExportToggle(f.clone())));
}

fn icon_pic(world: &mut World, file: Option<&Path>) -> Option<Handle<Image>> {
    let file = file?;
    let stamp = std::fs::metadata(file)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let key = format!("{}@{stamp}", file.display());
    if let Some((k, h)) = &world.resource::<Studio>().export_ui.icon_pic
        && *k == key
    {
        return Some(h.clone());
    }
    let img = image::open(file).ok()?.thumbnail(192, 192).to_rgba8();
    let (w, h) = img.dimensions();
    let handle = world.resource_mut::<Assets<Image>>().add(Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        img.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));
    world
        .resource_mut::<Studio>()
        .bypass_change_detection()
        .export_ui
        .icon_pic = Some((key, handle.clone()));
    Some(handle)
}

pub fn build_page(world: &mut World, body: Entity) {
    // the assets plan follows the project: start it (a no-op when it is current)
    world
        .resource_mut::<Studio>()
        .bypass_change_detection()
        .export_plan(false);
    let v = view(world.resource::<Studio>());
    let pic = icon_pic(world, v.icon_file.as_deref());
    ui::build(world, |c, theme| {
        if !v.open {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.export.empty",
                Icon::Bolt,
                "No project",
                "Open a project to package it as an app.",
                None,
            );
            return;
        }
        let root = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    width: Val::Percent(100.0),
                    min_height: Val::Px(0.0),
                    ..default()
                },
                tid("studio.export.root"),
                ChildOf(body),
            ))
            .id();
        let scroll = ui::scroll_area(c, root);
        let col = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    width: Val::Percent(100.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(scroll),
            ))
            .id();
        head(c, theme, col, &v);
        platform_section(c, theme, col, &v);
        identity(c, theme, col, &v);
        icon_section(c, theme, col, &v, pic);
        metadata(c, theme, col, &v);
        build_section(c, theme, col, &v);
        assets_section(c, theme, col, &v);
        output_section(c, theme, col, &v);
        last_export(c, theme, col, &v);
        footer(c, theme, root, &v);
    });
}

fn head(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    let top = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(Val::Px(12.0), Val::Px(10.0)),
                row_gap: Val::Px(2.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(col),
        ))
        .id();
    ui::label(
        c,
        theme,
        top,
        TextRole::Title,
        token::TEXT_PRIMARY,
        match v.platform.as_str() {
            "android" => "Export for Android",
            "web" => "Export for the web",
            _ => "Export for macOS",
        },
    );
    ui::label(
        c,
        theme,
        top,
        TextRole::Small,
        token::TEXT_SECONDARY,
        v.summary.clone(),
    );
    c.spawn((
        Text::new("Saved in Prism.toml under [export]; every change is a step in History."),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        ChildOf(top),
    ));
    let row = ui::hbox(c, top, 8.0);
    action(
        c,
        theme,
        row,
        ("edit", "Prism.toml", Icon::Edit, ButtonKind::Ghost),
        ExportCmd::EditManifest,
        true,
    );
}

fn identity(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    let fs = [
        Field::Title,
        Field::Identifier,
        Field::Version,
        Field::Build,
        Field::Author,
        Field::Copyright,
    ];
    let Some(body) = section(
        c,
        theme,
        col,
        v,
        "identity",
        "Identity",
        problems_in(v, &fs),
    ) else {
        return;
    };
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Title,
        false,
        1.0,
        "The name of the app: Halflight.app. Empty: the project's name.",
    );
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Identifier,
        false,
        1.0,
        "Reverse-DNS, unique to your app: com.studio.halflight. Empty: dev.prism.<name>.",
    );
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Version,
        false,
        1.0,
        "What players see: 1, 1.2 or 1.2.3. Empty: the Cargo package's version.",
    );
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Build,
        false,
        1.0,
        "A whole number that only goes up. Each upload to a store needs a new one.",
    );
    let bump = controls(c, body);
    action(
        c,
        theme,
        bump,
        ("bump", "Bump build", Icon::Plus, ButtonKind::Secondary),
        ExportCmd::BumpBuild,
        !v.running,
    );
    caption(
        c,
        theme,
        bump,
        match v.last_build {
            Some(b) => format!("Prism.toml has {b}; Bump makes it {}", b + 1),
            None => "no build number written yet".to_string(),
        },
    );
    toggle_row(
        c,
        theme,
        body,
        v,
        &Field::AutoBump,
        "Add one to the build number after every successful export.",
    );
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Author,
        false,
        1.0,
        "The person or company. It makes the default copyright line (© Author).",
    );
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Copyright,
        true,
        1.0,
        "Shown in the About box: © 2026 Studio. Empty: © and the author.",
    );
}

fn icon_section(
    c: &mut Commands,
    theme: &PrismTheme,
    col: Entity,
    v: &View,
    pic: Option<Handle<Image>>,
) {
    let Some(body) = section(
        c,
        theme,
        col,
        v,
        "icon",
        "Icon",
        problems_in(v, &[Field::Icon]),
    ) else {
        return;
    };
    let line = c
        .spawn((
            Node {
                padding: UiRect::new(Val::Px(28.0), Val::Px(12.0), Val::Px(6.0), Val::Px(8.0)),
                column_gap: Val::Px(14.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(body),
        ))
        .id();
    let frame = c
        .spawn((
            Node {
                width: Val::Px(96.0),
                height: Val::Px(96.0),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(20.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme.color(token::PREVIEW_BG)),
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            tid("studio.export.icon.preview"),
            ChildOf(line),
        ))
        .id();
    match pic {
        Some(h) => {
            c.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                ImageNode::new(h),
                tid("studio.export.icon.image"),
                ChildOf(frame),
            ));
        }
        None => {
            ui::icon(c, theme, frame, Icon::Textures, 28.0, token::TEXT_DISABLED);
        }
    }
    let side = ui::vbox(c, line, 6.0);
    let shown = v.shown.get(&Field::Icon).cloned().unwrap_or_default();
    let ext = shown.rsplit('.').next().unwrap_or("").to_lowercase();
    ui::label(
        c,
        theme,
        side,
        TextRole::Small,
        token::TEXT_SECONDARY,
        if shown.is_empty() {
            "No icon: the app gets the generic one".to_string()
        } else {
            format!("{} · {}", if ext == "icns" { "ICNS" } else { "PNG" }, shown)
        },
    );
    let btns = ui::hbox(c, side, 6.0);
    c.entity(btns).insert(Node {
        flex_wrap: FlexWrap::Wrap,
        row_gap: Val::Px(4.0),
        column_gap: Val::Px(6.0),
        align_items: AlignItems::Center,
        ..default()
    });
    action(
        c,
        theme,
        btns,
        (
            "icon.choose",
            "Choose…",
            Icon::Folder,
            ButtonKind::Secondary,
        ),
        ExportCmd::Pick(Pick::Icon),
        true,
    );
    action(
        c,
        theme,
        btns,
        (
            "icon.generate",
            "Generate .icns",
            Icon::Refresh,
            ButtonKind::Secondary,
        ),
        ExportCmd::GenerateIcns,
        ext == "png" && v.checks.get(&Field::Icon).is_some_and(Check::ok),
    );
    action(
        c,
        theme,
        btns,
        ("icon.clear", "Clear", Icon::Close, ButtonKind::Ghost),
        ExportCmd::Set(Field::Icon, String::new()),
        v.written.contains(&Field::Icon),
    );
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Icon,
        true,
        1.0,
        "A square PNG of 512 px or more, or a ready .icns, from the project folder. An icon from elsewhere is copied into branding/.",
    );
}

fn metadata(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    let fs = [Field::Description, Field::Category, Field::MinMacos];
    let Some(body) = section(
        c,
        theme,
        col,
        v,
        "metadata",
        "Metadata",
        problems_in(v, &fs),
    ) else {
        return;
    };
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Description,
        true,
        3.0,
        "One or two sentences about the game: the bundle's description and the report.",
    );
    let (row, slot) = spawn_property_row(
        c,
        theme,
        body,
        "studio.export.field.category.row",
        "Category",
        Pillar::Tools,
        Some("Where a store lists the app (LSApplicationCategoryType)."),
        RowInit {
            modified: Some(v.written.contains(&Field::Category)),
            ..default()
        },
    );
    c.entity(row)
        .insert(Name::new("studio.export.field.category.row".to_string()));
    let current = v.shown.get(&Field::Category).cloned().unwrap_or_default();
    let mut values = vec![String::new()];
    let mut names = vec!["None".to_string()];
    for (id, name) in CATEGORIES {
        values.push((*id).to_string());
        names.push((*name).to_string());
    }
    if !current.is_empty() && !values.contains(&current) {
        values.push(current.clone());
        names.push(current.clone());
    }
    let sel = values.iter().position(|x| *x == current).unwrap_or(0);
    let mut spec = EnumSpec::new(names);
    spec.pillar = Pillar::Tools;
    let e = spawn_enum_field(c, theme, slot, "studio.export.field.category", spec, sel);
    c.entity(e)
        .insert((KitField, ExportEnum(Field::Category, values)));
    text_row(
        c,
        theme,
        body,
        v,
        &Field::MinMacos,
        false,
        1.0,
        "The oldest macOS that opens the app. Empty: 12.0.",
    );
}

/// A dropdown whose entries are `(value, name)`.
fn choice_row(
    c: &mut Commands,
    theme: &PrismTheme,
    body: Entity,
    v: &View,
    f: Field,
    choices: &[(&str, &str)],
    doc: &str,
) {
    let id = format!("studio.export.field.{}", f.id());
    let (row, slot) = spawn_property_row(
        c,
        theme,
        body,
        format!("{id}.row"),
        f.label(),
        Pillar::Tools,
        Some(doc),
        RowInit {
            modified: Some(v.written.contains(&f)),
            ..default()
        },
    );
    c.entity(row).insert(Name::new(format!("{id}.row")));
    let shown = v.shown.get(&f).map_or("", String::as_str);
    let sel = choices.iter().position(|(id, _)| *id == shown).unwrap_or(0);
    let mut spec = EnumSpec::new(
        choices
            .iter()
            .map(|(_, n)| n.to_string())
            .collect::<Vec<_>>(),
    );
    spec.pillar = Pillar::Tools;
    let e = spawn_enum_field(c, theme, slot, id, spec, sel);
    let values = choices.iter().map(|(id, _)| id.to_string()).collect();
    c.entity(e).insert((KitField, ExportEnum(f, values)));
}

fn platform_section(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    let fs = [Field::Platform, Field::Orientation];
    let errors = problems_in(v, &fs) + usize::from(v.missing.is_some());
    let Some(body) = section(c, theme, col, v, "platform", "Platform", errors) else {
        return;
    };
    choice_row(
        c,
        theme,
        body,
        v,
        Field::Platform,
        fields::PLATFORMS,
        "What the game is built for: this computer, an Android phone, or the browser (experimental). The export for Windows and Linux is made on those systems.",
    );
    match v.platform.as_str() {
        "android" => {
            choice_row(
                c,
                theme,
                body,
                v,
                Field::Orientation,
                fields::ORIENTATIONS,
                "How the phone is held: [export.android] orientation.",
            );
            note(
                c,
                theme,
                body,
                "An .apk to install, and the .aab for the Play Store when your key is in the environment (docs/export.md).",
            );
        }
        "web" => note(
            c,
            theme,
            body,
            "A folder for a web server; with the zip on, the upload for itch.io. Needs a browser with WebGPU.",
        ),
        _ => {}
    }
    if let Some(why) = &v.missing {
        let row = controls(c, body);
        c.entity(row).insert(tid("studio.export.missing"));
        ui::icon(c, theme, row, Icon::Error, 14.0, token::STATUS_ERROR);
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_PRIMARY,
            format!("Cannot build for Android yet: {why}"),
        );
    }
}

fn build_section(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    let mut fs: Vec<Field> = v
        .profiles
        .iter()
        .map(|p| Field::Features(p.0.clone()))
        .collect();
    fs.push(Field::Target);
    let Some(body) = section(c, theme, col, v, "build", "Build", problems_in(v, &fs)) else {
        return;
    };
    let (row, slot) = spawn_property_row(
        c,
        theme,
        body,
        "studio.export.field.target.row",
        "Profile",
        Pillar::Tools,
        Some(
            "[targets.<name>] in Prism.toml: a Cargo profile and its features. `studio` never ships.",
        ),
        RowInit {
            modified: Some(v.written.contains(&Field::Target)),
            ..default()
        },
    );
    c.entity(row)
        .insert(Name::new("studio.export.field.target.row".to_string()));
    let names: Vec<String> = v.profiles.iter().map(|p| p.0.clone()).collect();
    let sel = names.iter().position(|n| *n == v.target).unwrap_or(0);
    let mut spec = EnumSpec::new(names.clone());
    spec.pillar = Pillar::Tools;
    let e = spawn_enum_field(c, theme, slot, "studio.export.field.target", spec, sel);
    c.entity(e)
        .insert((KitField, ExportEnum(Field::Target, names)));
    if let Some((_, cargo, _)) = v.profiles.iter().find(|p| p.0 == v.target) {
        note(
            c,
            theme,
            body,
            format!("Cargo profile `{cargo}`. The Studio's link is never in the binary."),
        );
    }
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Features(v.target.clone()),
        true,
        1.0,
        "Cargo features of the game for this profile, separated by commas.",
    );
    toggle_row(
        c,
        theme,
        body,
        v,
        &Field::Strip,
        "Remove the symbols from the binary in the bundle (it is mostly symbols). Backtraces lose their names; Cargo's build is left alone.",
    );
    toggle_row(
        c,
        theme,
        body,
        v,
        &Field::Zip,
        "Also write <name>-<version>-<build>-<platform>.zip beside the app.",
    );
}

fn assets_section(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    let Some(body) = section(c, theme, col, v, "assets", "Assets", 0) else {
        return;
    };
    toggle_row(
        c,
        theme,
        body,
        v,
        &Field::Prune,
        "Ship only the assets the main scene, the code and [export] include reach. Off: everything ships.",
    );
    let prune = v.flags.get(&Field::Prune).copied().unwrap_or(true);
    let line = controls(c, body);
    match (&v.plan, v.planning) {
        (None, true) => {
            ui::icon(c, theme, line, Icon::Busy, 14.0, token::ACCENT_TOOLS);
            ui::label(
                c,
                theme,
                line,
                TextRole::Small,
                token::TEXT_SECONDARY,
                "Checking what ships…",
            );
        }
        (None, false) => {
            ui::label(
                c,
                theme,
                line,
                TextRole::Small,
                token::TEXT_SECONDARY,
                "Not checked yet",
            );
        }
        (Some(p), planning) => {
            let id = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        ..default()
                    },
                    tid("studio.export.assets.summary"),
                    ChildOf(line),
                ))
                .id();
            ui::label(
                c,
                theme,
                id,
                TextRole::BodyStrong,
                token::TEXT_PRIMARY,
                format!("{} files ship · {}", p.kept, human_bytes(p.kept_bytes)),
            );
            ui::label(
                c,
                theme,
                id,
                TextRole::Small,
                if p.dropped.is_empty() {
                    token::TEXT_SECONDARY
                } else {
                    token::STATUS_WARNING
                },
                if !prune {
                    "Pruning is off: nothing is dropped".to_string()
                } else if p.dropped.is_empty() {
                    "Nothing is dropped: every asset is referenced".to_string()
                } else {
                    format!(
                        "{} dropped · {} not referenced",
                        p.dropped.len(),
                        human_bytes(p.dropped_bytes)
                    )
                },
            );
            ui::label(
                c,
                theme,
                id,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!(
                    "plus {} script files, {} (as source)",
                    p.scripts.0,
                    human_bytes(p.scripts.1)
                ),
            );
            if planning {
                ui::label(
                    c,
                    theme,
                    id,
                    TextRole::Caption,
                    token::ACCENT_TOOLS,
                    "checking again…",
                );
            }
        }
    }
    let buttons = controls(c, body);
    if let Some(p) = &v.plan
        && !p.dropped.is_empty()
        && prune
    {
        action(
            c,
            theme,
            buttons,
            (
                "assets.expand",
                if v.dropped_open {
                    "Hide what was dropped"
                } else {
                    "Show what was dropped"
                },
                if v.dropped_open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                ButtonKind::Secondary,
            ),
            ExportCmd::ToggleDropped,
            true,
        );
    }
    action(
        c,
        theme,
        buttons,
        (
            "assets.refresh",
            "Check again",
            Icon::Refresh,
            ButtonKind::Ghost,
        ),
        ExportCmd::Refresh,
        !v.planning,
    );
    let Some(p) = &v.plan else { return };
    if v.dropped_open && prune {
        let list = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    margin: UiRect::new(Val::Px(28.0), Val::Px(12.0), Val::Px(0.0), Val::Px(4.0)),
                    padding: UiRect::all(Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    row_gap: Val::Px(2.0),
                    ..default()
                },
                BackgroundColor(theme.color(token::FIELD_BG)),
                BorderColor::all(theme.color(token::BORDER_SUBTLE)),
                tid("studio.export.assets.dropped"),
                ChildOf(body),
            ))
            .id();
        for (i, d) in p.dropped.iter().take(200).enumerate() {
            let row = ui::hbox(c, list, 8.0);
            c.entity(row)
                .insert(tid(format!("studio.export.assets.dropped.{i}")));
            ui::label(
                c,
                theme,
                row,
                TextRole::MonoSmall,
                token::TEXT_PRIMARY,
                d.path.clone(),
            );
            ui::label(
                c,
                theme,
                row,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("{} · {}", human_bytes(d.size), d.reason),
            );
        }
        if p.dropped.len() > 200 {
            caption(
                c,
                theme,
                list,
                format!(
                    "and {} more (the report lists them all)",
                    p.dropped.len() - 200
                ),
            );
        }
    }
    if !p.by_kind.is_empty() {
        let mut kinds: BTreeMap<u64, Vec<String>> = BTreeMap::new();
        for (k, n, b) in &p.by_kind {
            kinds
                .entry(u64::MAX - b)
                .or_default()
                .push(format!("{k} {n} · {}", human_bytes(*b)));
        }
        let text = kinds
            .into_values()
            .flatten()
            .take(6)
            .collect::<Vec<_>>()
            .join("   ");
        note(c, theme, body, format!("By kind: {text}"));
    }
}

fn output_section(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    let Some(body) = section(
        c,
        theme,
        col,
        v,
        "output",
        "Output",
        problems_in(v, &[Field::Out]),
    ) else {
        return;
    };
    text_row(
        c,
        theme,
        body,
        v,
        &Field::Out,
        true,
        1.0,
        "Where the .app and the zip go, from the project folder. Empty: dist/<profile>.",
    );
    let btns = controls(c, body);
    action(
        c,
        theme,
        btns,
        ("out.choose", "Choose…", Icon::Folder, ButtonKind::Secondary),
        ExportCmd::Pick(Pick::Out),
        true,
    );
    action(
        c,
        theme,
        btns,
        (
            "out.reveal",
            "Open folder",
            Icon::ExternalLink,
            ButtonKind::Ghost,
        ),
        ExportCmd::RevealBuild(v.out_dir.clone()),
        v.out_dir.is_dir(),
    );
    let label = controls(c, body);
    ui::label(
        c,
        theme,
        label,
        TextRole::SmallStrong,
        token::TEXT_SECONDARY,
        if v.builds.is_empty() {
            "No builds in this folder yet".to_string()
        } else {
            format!("Builds in this folder ({})", v.builds.len())
        },
    );
    for (i, b) in v.builds.iter().take(12).enumerate() {
        let row = c
            .spawn((
                Node {
                    min_height: Val::Px(theme.metrics().row + 6.0),
                    padding: UiRect::new(Val::Px(28.0), Val::Px(12.0), Val::Px(2.0), Val::Px(2.0)),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                tid(format!("studio.export.build.{i}")),
                ChildOf(body),
            ))
            .id();
        ui::icon(
            c,
            theme,
            row,
            Icon::Cube,
            14.0,
            if b.app_exists {
                token::ACCENT_TOOLS
            } else {
                token::TEXT_DISABLED
            },
        );
        let text = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    min_width: Val::Px(0.0),
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        let r = &b.record;
        let title = if r.version.is_empty() {
            r.title.clone()
        } else {
            format!("{} {} ({})", r.title, r.version, r.build)
        };
        ui::label(c, theme, text, TextRole::Small, token::TEXT_PRIMARY, title);
        let mut parts = vec![human_bytes(b.bytes)];
        if let Some(z) = r.zip_bytes.filter(|_| b.zip_exists) {
            parts.push(format!("zip {}", human_bytes(z)));
        }
        if !r.profile.is_empty() {
            parts.push(r.profile.clone());
        }
        if r.stripped {
            parts.push("stripped".into());
        }
        if r.at > 0 {
            parts.push(prism_studio_core::config::ago(v.now, r.at));
        }
        if !b.app_exists && !b.zip_exists {
            parts.push("removed".into());
        }
        ui::label(
            c,
            theme,
            text,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            parts.join(" · "),
        );
        if b.app_exists || b.zip_exists {
            action(
                c,
                theme,
                row,
                (
                    &format!("build.{i}.reveal"),
                    "Reveal",
                    Icon::ExternalLink,
                    ButtonKind::Ghost,
                ),
                ExportCmd::RevealBuild(b.path.clone()),
                true,
            );
        }
    }
}

fn last_export(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    if v.problems.is_empty() && !v.started {
        return;
    }
    let errors = v.problems.iter().filter(|p| p.0 == Severity::Error).count();
    let Some(body) = section(c, theme, col, v, "last", "Check and last export", errors) else {
        return;
    };
    let pad = |c: &mut Commands| {
        c.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::new(Val::Px(28.0), Val::Px(12.0), Val::Px(2.0), Val::Px(4.0)),
                row_gap: Val::Px(3.0),
                ..default()
            },
            ChildOf(body),
        ))
        .id()
    };
    if !v.problems.is_empty() {
        let list = pad(c);
        caption(c, theme, list, "Check");
        for (i, (sev, text)) in v.problems.iter().enumerate() {
            let (glyph, color) = match sev {
                Severity::Error => (Icon::Error, token::STATUS_ERROR),
                _ => (Icon::Warning, token::STATUS_WARNING),
            };
            let row = ui::hbox(c, list, 6.0);
            c.entity(row)
                .insert(tid(format!("studio.export.problem.{i}")));
            ui::icon(c, theme, row, glyph, 14.0, color);
            ui::label(
                c,
                theme,
                row,
                TextRole::Small,
                token::TEXT_PRIMARY,
                text.clone(),
            );
        }
    }
    if let Some(ExportOutcome::Success(o)) = &v.outcome {
        let list = pad(c);
        caption(c, theme, list, "Report");
        for line in o.report.render().lines().take(40) {
            ui::label(
                c,
                theme,
                list,
                TextRole::Small,
                token::TEXT_SECONDARY,
                line.to_string(),
            );
        }
        caption(
            c,
            theme,
            list,
            format!("Report file: {}", o.report_txt.display()),
        );
    }
    if !v.log.is_empty() {
        let list = pad(c);
        caption(c, theme, list, "Log");
        for (level, text) in &v.log {
            let color = match level {
                LogLevel::Info => token::TEXT_SECONDARY,
                LogLevel::Warn => token::STATUS_WARNING,
                LogLevel::Error => token::STATUS_ERROR,
            };
            ui::label(c, theme, list, TextRole::Small, color, text.clone());
        }
    }
    let list = pad(c);
    caption(c, theme, list, "Not yet");
    for (platform, why) in export::NOT_YET {
        ui::label(
            c,
            theme,
            list,
            TextRole::Small,
            token::TEXT_TERTIARY,
            format!("{platform}: {why}"),
        );
    }
}

/// Progress, Cancel, Reveal, Run and Export: always on screen.
fn footer(c: &mut Commands, theme: &PrismTheme, root: Entity, v: &View) {
    let bar = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                row_gap: Val::Px(6.0),
                border: UiRect::top(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            BorderColor::all(theme.color(token::BORDER_DEFAULT)),
            tid("studio.export.footer"),
            ChildOf(root),
        ))
        .id();
    let success = matches!(v.outcome, Some(ExportOutcome::Success(_)));
    let (glyph, color, line) = if v.running {
        let stage = v.stage.map_or("Starting", |s| s.label());
        (
            Icon::Busy,
            token::ACCENT_TOOLS,
            format!("Exporting · {stage} · {:.0} s", v.seconds),
        )
    } else {
        match &v.outcome {
            None => (
                Icon::Cube,
                token::TEXT_TERTIARY,
                format!("Ready · {}", v.summary),
            ),
            Some(ExportOutcome::Success(o)) => {
                let strip = if o.report.stripped {
                    format!(
                        " (binary {} → {})",
                        human_bytes(o.report.binary_bytes_built),
                        human_bytes(o.report.binary_bytes)
                    )
                } else {
                    String::new()
                };
                (
                    Icon::Success,
                    token::STATUS_SUCCESS,
                    format!(
                        "Exported {} · {}{strip} · {} kept, {} dropped",
                        o.app.file_name().unwrap_or_default().to_string_lossy(),
                        human_bytes(o.report.bundle_bytes),
                        o.report.kept,
                        o.report.dropped.len()
                    ),
                )
            }
            Some(ExportOutcome::Blocked) => (
                Icon::Error,
                token::STATUS_ERROR,
                "Blocked: fix the errors under Check; nothing was built".into(),
            ),
            Some(ExportOutcome::Failed(why)) => {
                (Icon::Error, token::STATUS_ERROR, format!("Failed: {why}"))
            }
            Some(ExportOutcome::Cancelled) => (
                Icon::Warning,
                token::TEXT_TERTIARY,
                "Cancelled: no partial bundle was left".into(),
            ),
            Some(ExportOutcome::Planned(_)) => (Icon::Info, token::TEXT_TERTIARY, "Planned".into()),
        }
    };
    let status = ui::hbox(c, bar, 8.0);
    c.entity(status).insert((
        tid("studio.export.status"),
        Node {
            width: Val::Percent(100.0),
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..default()
        },
    ));
    ui::icon(c, theme, status, glyph, 16.0, color);
    c.spawn((
        Text::new(line),
        theme.text(TextRole::Small),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            ..default()
        },
        tid("studio.export.status.text"),
        ChildOf(status),
    ));
    c.spawn((
        Text::new(""),
        theme.text(TextRole::Small),
        TextColor(theme.color(token::STATUS_ERROR)),
        InvalidNote,
        tid("studio.export.invalid"),
        ChildOf(status),
    ));
    if v.running {
        let track = c
            .spawn((
                Node {
                    height: Val::Px(4.0),
                    width: Val::Percent(100.0),
                    border_radius: BorderRadius::all(Val::Px(2.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_HIGH)),
                tid("studio.export.bar"),
                ChildOf(bar),
            ))
            .id();
        c.spawn((
            Node {
                height: Val::Percent(100.0),
                width: Val::Percent((v.fraction * 100.0).max(2.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::ACCENT_TOOLS)),
            ChildOf(track),
        ));
    }
    if v.started {
        let stages = ui::hbox(c, bar, 10.0);
        for st in Stage::ALL {
            let (glyph, color) = if v.done.contains(&st) {
                (Icon::Success, token::STATUS_SUCCESS)
            } else if v.stage == Some(st) && v.running {
                (Icon::Busy, token::ACCENT_TOOLS)
            } else {
                (Icon::Minus, token::TEXT_TERTIARY)
            };
            let one = ui::hbox(c, stages, 4.0);
            ui::icon(c, theme, one, glyph, 12.0, color);
            ui::label(
                c,
                theme,
                one,
                TextRole::Caption,
                token::TEXT_SECONDARY,
                st.label(),
            );
        }
    }
    let buttons = ui::hbox(c, bar, 6.0);
    c.entity(buttons).insert(Node {
        justify_content: JustifyContent::FlexEnd,
        align_items: AlignItems::Center,
        column_gap: Val::Px(6.0),
        flex_wrap: FlexWrap::Wrap,
        row_gap: Val::Px(4.0),
        ..default()
    });
    action(
        c,
        theme,
        buttons,
        ("cancel", "Cancel", Icon::Close, ButtonKind::Secondary),
        ExportCmd::Cancel,
        v.running,
    );
    action(
        c,
        theme,
        buttons,
        (
            "reveal",
            "Reveal in Finder",
            Icon::Folder,
            ButtonKind::Secondary,
        ),
        ExportCmd::Reveal,
        success,
    );
    // what was built, not what the form says now
    let built = match &v.outcome {
        Some(ExportOutcome::Success(o)) => o.report.platform.as_str(),
        _ => v.platform.as_str(),
    };
    if built == "android" {
        let label = if v.installing {
            "Installing…"
        } else {
            "Install on phone"
        };
        action(
            c,
            theme,
            buttons,
            ("install", label, Icon::Play, ButtonKind::Secondary),
            ExportCmd::Install,
            success && !v.installing,
        );
    } else if built != "web" {
        action(
            c,
            theme,
            buttons,
            ("run", "Run build", Icon::Play, ButtonKind::Secondary),
            ExportCmd::Run,
            success,
        );
    }
    let start = action(
        c,
        theme,
        buttons,
        ("start", "Export", Icon::Play, ButtonKind::Primary),
        ExportCmd::Start,
        !v.running,
    );
    c.entity(start).insert(StartButton);
}

// ---- typing -----------------------------------------------------------------------------------------

pub fn plugin(app: &mut App) {
    app.add_observer(on_toast_action)
        .add_observer(on_toggle)
        .add_observer(on_enum)
        .add_observer(on_reset)
        .add_observer(on_key)
        .add_systems(Update, tick);
}

fn on_toast_action(ev: On<ToastAction>, mut out: MessageWriter<StudioCommand>) {
    match ev.id.as_str() {
        "studio.export.reveal" => {
            out.write(StudioCommand::Export(ExportCmd::Reveal));
        }
        "studio.export.install" => {
            out.write(StudioCommand::Export(ExportCmd::Install));
        }
        "studio.export.show" => {
            out.write(StudioCommand::Export(ExportCmd::Show));
        }
        _ => {}
    }
}

fn on_toggle(
    ev: On<ValueChange<bool>>,
    toggles: Query<&ExportToggle>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(t) = toggles.get(ev.source) else {
        return;
    };
    // the panel already shows it; only a real change is written
    if studio.export_flag(&t.0) != ev.value {
        out.write(StudioCommand::Export(ExportCmd::Set(
            t.0.clone(),
            ev.value.to_string(),
        )));
    }
}

fn on_enum(
    ev: On<ValueChange<usize>>,
    fields: Query<&ExportEnum>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(e) = fields.get(ev.source) else { return };
    let Some(v) = e.1.get(ev.value) else { return };
    if studio.export_shown(&e.0) != *v {
        out.write(StudioCommand::Export(ExportCmd::Set(
            e.0.clone(),
            v.clone(),
        )));
    }
}

/// The reset arrow of a row: the key goes, the default shows.
fn on_reset(
    ev: On<ResetValue>,
    inputs: Query<&ExportInput>,
    toggles: Query<&ExportToggle>,
    enums: Query<&ExportEnum>,
    mut out: MessageWriter<StudioCommand>,
) {
    let field = inputs
        .get(ev.entity)
        .map(|i| i.field.clone())
        .or_else(|_| toggles.get(ev.entity).map(|t| t.0.clone()))
        .or_else(|_| enums.get(ev.entity).map(|e| e.0.clone()));
    if let Ok(f) = field {
        out.write(StudioCommand::Export(ExportCmd::Set(f, String::new())));
    }
}

/// `Enter` in a one-line field writes it and leaves the field.
fn on_key(
    mut ev: On<FocusedInput<KeyboardInput>>,
    inputs: Query<(&ExportInput, &EditableText)>,
    mut focus: ResMut<InputFocus>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok((_, t)) = inputs.get(ev.event_target()) else {
        return;
    };
    if ev.input.state != ButtonState::Pressed
        || !matches!(ev.input.logical_key, Key::Enter)
        || t.visible_lines.is_some_and(|l| l > 1.0)
    {
        return;
    }
    ev.propagate(false);
    focus.clear();
    out.write(StudioCommand::Export(ExportCmd::Commit));
}

/// Every frame: what is typed becomes a draft and is checked; a field that lost the focus is
/// written; the footer says how many fields are refused. Nothing is built again.
#[allow(clippy::too_many_arguments)]
fn tick(
    focus: Res<InputFocus>,
    mut studio: ResMut<Studio>,
    mut inputs: Query<(Entity, &mut ExportInput, &EditableText)>,
    mut warns: Query<(&mut Text, &mut Node), Without<InvalidNote>>,
    mut notes: Query<&mut Text, With<InvalidNote>>,
    start: Query<Entity, With<StartButton>>,
    mut commands: Commands,
    mut out: MessageWriter<StudioCommand>,
) {
    if inputs.is_empty() {
        return;
    }
    let focused = focus.get();
    let mut blurred = false;
    for (e, mut input, t) in &mut inputs {
        let text = t.value().to_string();
        let now_focused = focused == Some(e);
        if input.focused && !now_focused {
            blurred = true;
        }
        input.focused = now_focused;
        if text == input.shown {
            continue;
        }
        input.shown.clone_from(&text);
        let st = studio.bypass_change_detection();
        let Some(s) = st.session() else { continue };
        let check = fields::check(s.project(), &input.field, &text);
        let baseline = st.export_shown(&input.field);
        match &check.error {
            Some(m) => {
                commands.entity(e).insert(FieldError(m.clone()));
            }
            None => {
                commands.entity(e).remove::<FieldError>();
            }
        }
        if let Ok((mut tx, mut node)) = warns.get_mut(input.warn) {
            match &check.warning {
                Some(w) if check.ok() => {
                    tx.0.clone_from(w);
                    node.display = Display::Flex;
                }
                _ => node.display = Display::None,
            }
        }
        st.export_ui.drafts.insert(
            input.field.clone(),
            Draft {
                text,
                baseline,
                check,
            },
        );
    }
    if blurred {
        out.write(StudioCommand::Export(ExportCmd::Commit));
    }
    let bad = studio.export_ui.invalid();
    for mut n in &mut notes {
        let want = if bad == 0 {
            String::new()
        } else {
            format!("{bad} field{} to fix", if bad == 1 { "" } else { "s" })
        };
        if n.0 != want {
            n.0 = want;
        }
    }
    for b in &start {
        if bad > 0 {
            commands.entity(b).insert(InteractionDisabled);
        } else if !studio.export_running() {
            commands.entity(b).remove::<InteractionDisabled>();
        }
    }
}

/// What the scripted check needs to drive the form like a hand would.
pub mod testing {
    use super::*;

    /// The widget with this id (its `Name`).
    pub fn entity(w: &mut World, id: &str) -> Option<Entity> {
        let mut q = w.query::<(Entity, &Name)>();
        q.iter(w).find(|(_, n)| n.as_str() == id).map(|(e, _)| e)
    }

    /// Where a widget is on screen, in the window's pixels.
    pub fn rect(w: &mut World, id: &str) -> Option<Rect> {
        let e = entity(w, id)?;
        let n = w.get::<ComputedNode>(e)?;
        let t = w.get::<UiGlobalTransform>(e)?;
        Some(Rect::from_center_size(t.translation, n.size()))
    }

    /// The text control of a field.
    pub fn input(w: &mut World, f: &Field) -> Option<Entity> {
        let mut q = w.query::<(Entity, &ExportInput)>();
        q.iter(w).find(|(_, i)| i.field == *f).map(|(e, _)| e)
    }

    /// Types into a field (replacing what is there) and gives it the focus.
    pub fn type_into(w: &mut World, f: &Field, text: &str) -> bool {
        let Some(e) = input(w, f) else { return false };
        w.resource_mut::<InputFocus>()
            .set(e, bevy::input_focus::FocusCause::Navigated);
        let Some(mut t) = w.get_mut::<EditableText>(e) else {
            return false;
        };
        t.queue_edit(bevy::text::TextEdit::SelectAll);
        t.queue_edit(bevy::text::TextEdit::Insert(text.into()));
        true
    }

    /// Takes the focus away (the field is written).
    pub fn blur(w: &mut World) {
        w.resource_mut::<InputFocus>().clear();
    }

    /// The error shown under a field.
    pub fn error(w: &mut World, f: &Field) -> Option<String> {
        let e = input(w, f)?;
        w.get::<FieldError>(e).map(|x| x.0.clone())
    }

    /// The `Text` of a widget.
    pub fn text(w: &mut World, id: &str) -> Option<String> {
        let e = entity(w, id)?;
        w.get::<Text>(e).map(|t| t.0.clone())
    }

    pub fn disabled(w: &mut World, id: &str) -> bool {
        entity(w, id).is_some_and(|e| w.get::<InteractionDisabled>(e).is_some())
    }
}
