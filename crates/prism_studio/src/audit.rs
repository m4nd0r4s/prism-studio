//! The undo audit (S10): every command the Studio can be given, and how it is undone.
//!
//! Each command enum has one table here, written as an exhaustive `match` (no `_` arm): adding a
//! command to any of them does not compile until it is classified. A command is
//!
//! * [`Undo::Doc`]: an edit of a document, through the document manager: one step of that
//!   document's stack (`Cmd+Z` with it focused, *Edit ▸ Undo (project)*, the History panel);
//! * [`Undo::Linked`]: edits of several documents that are **one** group, undone together;
//! * [`Undo::Project`]: a file operation (create, rename, move, delete, import settings): one
//!   group of the project stack, with every rewritten referrer in it;
//! * [`Undo::Delegates`]: sends the command on to another enum (classified there);
//! * [`Undo::Not`]: changes nothing that a file holds, or is not an edit, and says why.
//!
//! The scripted check `history` runs a sample of the `Doc`, `Linked` and `Project` commands on a
//! fixture project and fails when a command leaves a file changed that no undo gives back.

use crate::commands::StudioCommand;

/// How a command is undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undo {
    /// One step of one document's stack.
    Doc,
    /// Several documents, one group.
    Linked,
    /// One group of the project stack (file operations).
    Project,
    /// Sends the command to another enum.
    Delegates,
    /// Not undoable, and why.
    Not(&'static str),
}

/// Only changes what is on screen (selection, zoom, filters, panels): nothing a file holds.
pub const VIEW: &str = "view state: selection, camera, filters, layout; no file holds it";
/// Starts, stops or steers the game, a build, the debugger or the profiler.
pub const RUN: &str =
    "controls a running process (game, build, debugger, profiler); no document changes";
/// Opens, closes or leaves a project, a window or a document.
pub const LIFE: &str =
    "opens or closes a project, document or window; closing keeps the stack for the session";
/// Writes the saved state of a document.
pub const SAVE: &str =
    "writes the saved state or drops an autosave; the stacks keep working after it";
/// Is undo or redo, or walks the history.
pub const META: &str = "is undo, redo or a jump along the history itself";
/// Only asks a question; the answer is the command that changes something.
pub const ASKS: &str = "asks for a name or a confirmation; the command it leads to is undoable";
/// The answer to the prompt on screen.
pub const ANSWER: &str = "answers a prompt; what the prompt does is undoable on its own";
/// An edit of the running game, collected in the play change set.
pub const LIVE_SET: &str = "acts on the running game; the change set keeps the edits and Keep writes them as one undo step";

macro_rules! table {
    ($fn:ident, $names:ident, $ty:ty, { $( $p:pat => $k:expr ),+ $(,)? }) => {
        /// How each command of the enum is undone.
        #[allow(unused_variables)]
        pub fn $fn(c: &$ty) -> Undo {
            match c { $( $p => $k, )+ }
        }
        /// The same table as `(pattern, kind)`.
        pub const $names: &[(&str, Undo)] = &[ $( (stringify!($p), $k), )+ ];
    };
}

/// How a command of the Studio is undone (a wrapper command asks the enum it wraps).
pub fn classify(c: &StudioCommand) -> Undo {
    use StudioCommand as C;
    match c {
        C::Assets(c) => asset_table(c),
        C::Scene(c) => scene_table(c),
        C::Data(c) => data_table(c),
        C::Viewport(c) => viewport_table(c),
        C::Ui(c) => ui_table(c),
        C::Input(c) => input_table(c),
        C::GraphTab(c) => graph_table(c),
        C::Game(c) => game_table(c),
        C::BuildOut(c) => build_table(c),
        C::Export(c) => export_table(c),
        C::Dock(c) => dock_table(c),
        C::Console(c) => console_table(c),
        C::Profiler(c) => profiler_table(c),
        C::Sound(c) => sound_table(c),
        C::Economy(c) => economy_table(c),
        C::Secrets(c) => secrets_table(c),
        C::Residents(c) => residents_table(c),
        C::Trama(c) => trama_table(c),
        C::Debug(c) => debug_table(c),
        C::Live(c) => live_table(c),
        C::Market(c) => market_table(c),
        C::Ext(c) => ext_table(c),
        C::History(c) => match c {
            crate::history_ui::HistoryCmd::Recover(r) => recover_table(r),
            c => history_table(c),
        },
        c => studio_table(c),
    }
}

use crate::browser::AssetCmd;
use crate::build_ui::BuildCmd;
use crate::data_model::DataCmd;
use crate::debug_ui::DebugCmd;
use crate::dock::DockCmd;
use crate::economy_ui::EconomyCmd;
use crate::export_ui::ExportCmd;
use crate::game_view::GameCmd;
use crate::graph_tab::GraphTabCmd;
use crate::history_ui::HistoryCmd;
use crate::history_ui::RecoverCmd;
use crate::input_editor::model::InputCmd;
use crate::market_ui::MarketCmd;
use crate::play_ui::ConsoleCmd;
use crate::play_ui::LiveCmd;
use crate::profiler_ui::ProfilerCmd;
use crate::residents_ui::ResidentsCmd;
use crate::scene_model::SceneCmd;
use crate::secrets_ui::SecretsCmd;
use crate::sound_editor::SoundCmd;
use crate::trama_ui::TramaCmd;
use crate::ui_editor::model::UiCmd;
use crate::viewport::model::ViewportCmd;

table!(studio_table, STUDIO, crate::commands::StudioCommand, {
    StudioCommand::OpenProjectDialog => Undo::Not(LIFE),
    StudioCommand::NewProjectDialog => Undo::Not(LIFE),
    StudioCommand::OpenProject(..) => Undo::Not(LIFE),
    StudioCommand::NewProject(..) => Undo::Not(LIFE),
    StudioCommand::Welcome(..) => Undo::Not(LIFE),
    StudioCommand::CloseProject => Undo::Not(LIFE),
    StudioCommand::OpenDocument { .. } => Undo::Not(VIEW),
    StudioCommand::ScriptGoto { .. } => Undo::Not(VIEW),
    StudioCommand::MigrateScripts => Undo::Linked,
    StudioCommand::ActivateDocument(..) => Undo::Not(VIEW),
    StudioCommand::CloseDocument(..) => Undo::Not(LIFE),
    StudioCommand::Save => Undo::Not(SAVE),
    StudioCommand::SaveAll => Undo::Not(SAVE),
    StudioCommand::Undo => Undo::Not(META),
    StudioCommand::Redo => Undo::Not(META),
    StudioCommand::Build => Undo::Not(RUN),
    StudioCommand::Check => Undo::Not(RUN),
    StudioCommand::CancelBuild => Undo::Not(RUN),
    StudioCommand::Settings => Undo::Not(VIEW),
    StudioCommand::ShowBuild => Undo::Not(VIEW),
    StudioCommand::SetViewMode(..) => Undo::Not(VIEW),
    StudioCommand::ToggleNode(..) => Undo::Not(VIEW),
    StudioCommand::Answer(..) => Undo::Not(ANSWER),
    StudioCommand::WindowCloseRequested => Undo::Not(LIFE),
    StudioCommand::Quit => Undo::Not(LIFE),
    StudioCommand::Assets(..) => Undo::Delegates,
    StudioCommand::Scene(..) => Undo::Delegates,
    StudioCommand::Data(..) => Undo::Delegates,
    StudioCommand::Viewport(..) => Undo::Delegates,
    StudioCommand::Ui(..) => Undo::Delegates,
    StudioCommand::Input(..) => Undo::Delegates,
    StudioCommand::GraphTab(..) => Undo::Delegates,
    StudioCommand::Play => Undo::Not(RUN),
    StudioCommand::RunStandalone => Undo::Not(RUN),
    StudioCommand::PlayOptimized => Undo::Not(RUN),
    StudioCommand::Stop => Undo::Not(RUN),
    StudioCommand::Restart => Undo::Not(RUN),
    StudioCommand::TogglePlay => Undo::Not(RUN),
    StudioCommand::Pause => Undo::Not(RUN),
    StudioCommand::Step => Undo::Not(RUN),
    StudioCommand::BuildOut(..) => Undo::Delegates,
    StudioCommand::Export(..) => Undo::Delegates,
    StudioCommand::ShowGame => Undo::Not(VIEW),
    StudioCommand::GameCapture(..) => Undo::Not(VIEW),
    StudioCommand::Game(..) => Undo::Delegates,
    StudioCommand::OpenPalette => Undo::Not(VIEW),
    StudioCommand::PlayLastGood => Undo::Not(RUN),
    StudioCommand::ShowConsole => Undo::Not(VIEW),
    StudioCommand::ShowHostedPanel => Undo::Not(VIEW),
    StudioCommand::Dock(..) => Undo::Delegates,
    StudioCommand::Console(..) => Undo::Delegates,
    StudioCommand::Profiler(..) => Undo::Delegates,
    StudioCommand::Sound(..) => Undo::Delegates,
    StudioCommand::Economy(..) => Undo::Delegates,
    StudioCommand::Secrets(..) => Undo::Delegates,
    StudioCommand::Residents(..) => Undo::Delegates,
    StudioCommand::Trama(..) => Undo::Delegates,
    StudioCommand::Debug(..) => Undo::Delegates,
    StudioCommand::Live(..) => Undo::Delegates,
    StudioCommand::History(..) => Undo::Delegates,
    StudioCommand::Market(..) => Undo::Delegates,
    StudioCommand::Ext(..) => Undo::Delegates,
});

table!(scene_table, SCENE, crate::scene_model::SceneCmd, {
    SceneCmd::Select { .. } => Undo::Not(VIEW),
    SceneCmd::Deselect => Undo::Not(VIEW),
    SceneCmd::Ping(..) => Undo::Not(VIEW),
    SceneCmd::Toggle(..) => Undo::Not(VIEW),
    SceneCmd::Search(..) => Undo::Not(VIEW),
    SceneCmd::Create { .. } => Undo::Doc,
    SceneCmd::BeginRename(..) => Undo::Not(VIEW),
    SceneCmd::EndRename => Undo::Not(VIEW),
    SceneCmd::Rename { .. } => Undo::Doc,
    SceneCmd::Reparent { .. } => Undo::Doc,
    SceneCmd::Delete => Undo::Doc,
    SceneCmd::Duplicate => Undo::Doc,
    SceneCmd::SetHidden { .. } => Undo::Doc,
    SceneCmd::SetEnabled { .. } => Undo::Doc,
    SceneCmd::SetComponent { .. } => Undo::Doc,
    SceneCmd::AddComponentTo { .. } => Undo::Doc,
    SceneCmd::RemoveComponents { .. } => Undo::Doc,
    SceneCmd::SetFieldMany { .. } => Undo::Doc,
    SceneCmd::Paste { .. } => Undo::Doc,
    SceneCmd::SetLocked { .. } => Undo::Doc,
    SceneCmd::AddComponent { .. } => Undo::Doc,
    SceneCmd::RemoveComponent(..) => Undo::Doc,
    SceneCmd::SetField { .. } => Undo::Doc,
    SceneCmd::Show(..) => Undo::Not(VIEW),
    SceneCmd::Instantiate { .. } => Undo::Doc,
    SceneCmd::CreateFrom { .. } => Undo::Doc,
    SceneCmd::Unpack(..) => Undo::Doc,
    SceneCmd::MakePrefab => Undo::Doc,
    SceneCmd::Revert { .. } => Undo::Doc,
    SceneCmd::Apply { .. } => Undo::Linked,
    SceneCmd::SetParam { .. } => Undo::Doc,
    SceneCmd::CleanOrphans(..) => Undo::Doc,
    SceneCmd::MakeUnique { .. } => Undo::Linked,
    SceneCmd::OpenPrefab(..) => Undo::Not(VIEW),
    SceneCmd::ToggleSection(..) => Undo::Not(VIEW),
    SceneCmd::SetTransforms { .. } => Undo::Doc,
});

table!(ui_table, UI, crate::ui_editor::model::UiCmd, {
    UiCmd::Preset(..) => Undo::Not(VIEW),
    UiCmd::Size(..) => Undo::Not(VIEW),
    UiCmd::Zoom(..) => Undo::Not(VIEW),
    UiCmd::ZoomTo(..) => Undo::Not(VIEW),
    UiCmd::Fit => Undo::Not(VIEW),
    UiCmd::Pan(..) => Undo::Not(VIEW),
    UiCmd::Backdrop(..) => Undo::Not(VIEW),
    UiCmd::ToggleSafe => Undo::Not(VIEW),
    UiCmd::ToggleSnap => Undo::Not(VIEW),
    UiCmd::ToggleLive => Undo::Not(VIEW),
    UiCmd::Hover(..) => Undo::Not(VIEW),
    UiCmd::State(..) => Undo::Not(VIEW),
    UiCmd::Sample(..) => Undo::Not(VIEW),
    UiCmd::AddAtSelection(..) => Undo::Doc,
    UiCmd::Add { .. } => Undo::Doc,
    UiCmd::Move { .. } => Undo::Doc,
    UiCmd::SetProp { .. } => Undo::Doc,
    UiCmd::Anchor(..) => Undo::Doc,
    UiCmd::Align(..) => Undo::Doc,
    UiCmd::Distribute(..) => Undo::Doc,
    UiCmd::SelectMany { .. } => Undo::Not(VIEW),
    UiCmd::Resize { .. } => Undo::Doc,
    UiCmd::Edge { .. } => Undo::Doc,
    UiCmd::ResetProp { .. } => Undo::Doc,
    UiCmd::AddClass { .. } => Undo::Doc,
    UiCmd::RemoveClass { .. } => Undo::Doc,
    UiCmd::StyleToken { .. } => Undo::Doc,
    UiCmd::StyleRemoveToken { .. } => Undo::Doc,
    UiCmd::StyleProp { .. } => Undo::Doc,
    UiCmd::StyleRemoveProp { .. } => Undo::Doc,
    UiCmd::StyleAddClass { .. } => Undo::Doc,
    UiCmd::StyleRemoveClass { .. } => Undo::Doc,
    UiCmd::SetController(..) => Undo::Doc,
    UiCmd::SetEvent { .. } => Undo::Doc,
    UiCmd::CreateMethod(..) => Undo::Doc,
    UiCmd::OpenStyle(..) => Undo::Not(VIEW),
    UiCmd::ToggleSection(..) => Undo::Not(VIEW),
    UiCmd::SelectClass(..) => Undo::Not(VIEW),
});

table!(input_table, INPUT, crate::input_editor::model::InputCmd, {
    InputCmd::Select(..) => Undo::Not(VIEW),
    InputCmd::NewKind(..) => Undo::Not(VIEW),
    InputCmd::AddFromFields => Undo::Doc,
    InputCmd::Add { .. } => Undo::Doc,
    InputCmd::Delete { .. } => Undo::Doc,
    InputCmd::RenameFromField => Undo::Doc,
    InputCmd::Rename { .. } => Undo::Doc,
    InputCmd::SetKind { .. } => Undo::Doc,
    InputCmd::AddBinding { .. } => Undo::Doc,
    InputCmd::AddKeyFromField => Undo::Doc,
    InputCmd::RemoveBinding { .. } => Undo::Doc,
    InputCmd::SlotAdd { .. } => Undo::Doc,
    InputCmd::SlotRemove { .. } => Undo::Doc,
    InputCmd::SetDeadzone { .. } => Undo::Doc,
    InputCmd::SetInvert { .. } => Undo::Doc,
    InputCmd::SetContext { .. } => Undo::Doc,
    InputCmd::SetContextFromField => Undo::Doc,
    InputCmd::ToggleContext(..) => Undo::Not(VIEW),
    InputCmd::AddContextFromField => Undo::Doc,
    InputCmd::AddContext(..) => Undo::Doc,
    InputCmd::RenameContextStart(..) => Undo::Not(VIEW),
    InputCmd::RenameContextFromField => Undo::Doc,
    InputCmd::RenameContext { .. } => Undo::Doc,
    InputCmd::Listen(..) => Undo::Not(VIEW),
    InputCmd::AddOpen(..) => Undo::Not(VIEW),
    InputCmd::MoveBinding { .. } => Undo::Doc,
    InputCmd::ChordMod { .. } => Undo::Doc,
});

table!(data_table, DATA, crate::data_model::DataCmd, {
    DataCmd::SetField { .. } => Undo::Doc,
    DataCmd::Revert(..) => Undo::Doc,
    DataCmd::RevertAll => Undo::Doc,
    DataCmd::SetParent(..) => Undo::Doc,
});

table!(graph_table, GRAPH, crate::graph_tab::GraphTabCmd, {
    GraphTabCmd::Undo => Undo::Not(META),
    GraphTabCmd::Redo => Undo::Not(META),
    GraphTabCmd::Save => Undo::Not(SAVE),
    GraphTabCmd::Tidy => Undo::Doc,
    GraphTabCmd::Straighten => Undo::Doc,
    GraphTabCmd::Group => Undo::Doc,
    GraphTabCmd::Note => Undo::Doc,
    GraphTabCmd::Minimap => Undo::Not(VIEW),
    GraphTabCmd::PinNode => Undo::Not(VIEW),
});

table!(asset_table, ASSET, crate::browser::AssetCmd, {
    AssetCmd::Search(..) => Undo::Not(VIEW),
    AssetCmd::ToggleKind(..) => Undo::Not(VIEW),
    AssetCmd::ClearKinds => Undo::Not(VIEW),
    AssetCmd::MakeLocalCopy => Undo::Project,
    AssetCmd::SetMode(..) => Undo::Not(VIEW),
    AssetCmd::SetThumb(..) => Undo::Not(VIEW),
    AssetCmd::GoTo(..) => Undo::Not(VIEW),
    AssetCmd::ToggleDir(..) => Undo::Not(VIEW),
    AssetCmd::Click { .. } => Undo::Not(VIEW),
    AssetCmd::Reveal(..) => Undo::Not(VIEW),
    AssetCmd::Ping(..) => Undo::Not(VIEW),
    AssetCmd::Open(..) => Undo::Not(VIEW),
    AssetCmd::OpenEntity { .. } => Undo::Not(VIEW),
    AssetCmd::NewFolder => Undo::Not(ASKS),
    AssetCmd::NewMaterial => Undo::Not(ASKS),
    AssetCmd::NewScene => Undo::Not(ASKS),
    AssetCmd::NewScript => Undo::Not(ASKS),
    AssetCmd::NewInput => Undo::Not(ASKS),
    AssetCmd::NewGraph => Undo::Not(ASKS),
    AssetCmd::NewPostGraph => Undo::Not(ASKS),
    AssetCmd::NewTyped(..) => Undo::Not(ASKS),
    AssetCmd::NewVariant(..) => Undo::Not(ASKS),
    AssetCmd::NewData(..) => Undo::Not(ASKS),
    AssetCmd::NewDataChild(..) => Undo::Not(ASKS),
    AssetCmd::AddToScene(..) => Undo::Doc,
    AssetCmd::SetMainScene(..) => Undo::Project,
    AssetCmd::Rename => Undo::Not(ASKS),
    AssetCmd::EntryText(..) => Undo::Not(VIEW),
    AssetCmd::EntrySubmit => Undo::Project,
    AssetCmd::Delete => Undo::Not(ASKS),
    AssetCmd::ConfirmDelete => Undo::Project,
    AssetCmd::SaveAndRetry => Undo::Not(SAVE),
    AssetCmd::CancelPrompt => Undo::Not(VIEW),
    AssetCmd::Move { .. } => Undo::Project,
    AssetCmd::Undo => Undo::Not(META),
    AssetCmd::Redo => Undo::Not(META),
    AssetCmd::SetImport { .. } => Undo::Project,
    AssetCmd::ShowInFinder(..) => Undo::Not(VIEW),
    AssetCmd::ShowHistory(..) => Undo::Not(VIEW),
});

table!(viewport_table, VIEWPORT, crate::viewport::model::ViewportCmd, {
    ViewportCmd::SetTool(..) => Undo::Not(VIEW),
    ViewportCmd::SetSpace(..) => Undo::Not(VIEW),
    ViewportCmd::ToggleSnap => Undo::Not(VIEW),
    ViewportCmd::SetSnapTranslate(..) => Undo::Not(VIEW),
    ViewportCmd::SetSnapRotateDeg(..) => Undo::Not(VIEW),
    ViewportCmd::SetSnapScale(..) => Undo::Not(VIEW),
    ViewportCmd::SetShading(..) => Undo::Not(VIEW),
    ViewportCmd::ToggleShow(..) => Undo::Not(VIEW),
    ViewportCmd::ToggleOnlySelected => Undo::Not(VIEW),
    ViewportCmd::ToggleHideAll => Undo::Not(VIEW),
    ViewportCmd::TogglePixelInspector => Undo::Not(VIEW),
    ViewportCmd::ToggleSnapPopover => Undo::Not(VIEW),
    ViewportCmd::CloseSnapPopover => Undo::Not(VIEW),
    ViewportCmd::AlignView(..) => Undo::Not(VIEW),
    ViewportCmd::ToggleProjection => Undo::Not(VIEW),
    ViewportCmd::SetOrthographic(..) => Undo::Not(VIEW),
    ViewportCmd::SetFov(..) => Undo::Not(VIEW),
    ViewportCmd::SetFlySpeed(..) => Undo::Not(VIEW),
    ViewportCmd::Frame(..) => Undo::Not(VIEW),
});

table!(dock_table, DOCK, crate::dock::DockCmd, {
    DockCmd::Open(..) => Undo::Not(VIEW),
    DockCmd::Show(..) => Undo::Not(VIEW),
    DockCmd::Toggle(..) => Undo::Not(VIEW),
    DockCmd::FocusMode => Undo::Not(VIEW),
    DockCmd::ToggleBottom => Undo::Not(VIEW),
    DockCmd::Close(..) => Undo::Not(VIEW),
    DockCmd::Select { .. } => Undo::Not(VIEW),
    DockCmd::Reorder { .. } => Undo::Not(VIEW),
    DockCmd::Preset(..) => Undo::Not(VIEW),
    DockCmd::Reset => Undo::Not(VIEW),
    DockCmd::Maximise => Undo::Not(VIEW),
    DockCmd::Restore => Undo::Not(VIEW),
});

table!(console_table, CONSOLE, crate::play_ui::ConsoleCmd, {
    ConsoleCmd::ToggleLevel(..) => Undo::Not(VIEW),
    ConsoleCmd::ToggleGame => Undo::Not(VIEW),
    ConsoleCmd::ToggleStudio => Undo::Not(VIEW),
    ConsoleCmd::SetSearch(..) => Undo::Not(VIEW),
    ConsoleCmd::Clear => Undo::Not(VIEW),
    ConsoleCmd::TogglePause => Undo::Not(VIEW),
    ConsoleCmd::Select(..) => Undo::Not(VIEW),
    ConsoleCmd::ToggleExpand(..) => Undo::Not(VIEW),
    ConsoleCmd::Copy(..) => Undo::Not(VIEW),
    ConsoleCmd::ToEnd => Undo::Not(VIEW),
});

table!(live_table, LIVE, crate::play_ui::LiveCmd, {
    LiveCmd::Select(..) => Undo::Not(VIEW),
    LiveCmd::Toggle(..) => Undo::Not(VIEW),
    LiveCmd::Source(..) => Undo::Not(VIEW),
    LiveCmd::ToggleInternal => Undo::Not(VIEW),
    LiveCmd::SetField { .. } => Undo::Not(LIVE_SET),
    LiveCmd::Revert(..) => Undo::Not(LIVE_SET),
    LiveCmd::KeepAll => Undo::Not(LIVE_SET),
    LiveCmd::DiscardAll => Undo::Not(LIVE_SET),
    LiveCmd::ToggleKeep(..) => Undo::Not(VIEW),
});

table!(game_table, GAME, crate::game_view::GameCmd, {
    GameCmd::SetPreset(..) => Undo::Not(VIEW),
    GameCmd::Refresh => Undo::Not(VIEW),
});

table!(build_table, BUILD, crate::build_ui::BuildCmd, {
    BuildCmd::Filter(..) => Undo::Not(VIEW),
    BuildCmd::Fold(..) => Undo::Not(VIEW),
    BuildCmd::Select(..) => Undo::Not(VIEW),
    BuildCmd::Next => Undo::Not(VIEW),
    BuildCmd::Prev => Undo::Not(VIEW),
});

table!(profiler_table, PROFILER, crate::profiler_ui::ProfilerCmd, {
    ProfilerCmd::SetSource(..) => Undo::Not(RUN),
    ProfilerCmd::Toggle(..) => Undo::Not(RUN),
    ProfilerCmd::Pause => Undo::Not(RUN),
    ProfilerCmd::Capture => Undo::Not(RUN),
    ProfilerCmd::Pin => Undo::Not(RUN),
    ProfilerCmd::Clear => Undo::Not(RUN),
});

/// A take of the sound recorder is a file under `.prism/`, which the project does not track.
pub const RECORDING: &str =
    "plays a sound or writes a recording under .prism/recordings, which no document holds";

/// The Mercado panel plays on a ledger of its own (a plain map in memory): nothing of the project changes.
pub const LEDGER: &str =
    "moves the Mercado panel's own sandbox ledger in memory; no document or file changes";

table!(economy_table, ECONOMY, crate::economy_ui::EconomyCmd, {
    EconomyCmd::Reload => Undo::Not(LEDGER),
    EconomyCmd::Reset => Undo::Not(LEDGER),
    EconomyCmd::Day(..) => Undo::Not(LEDGER),
    EconomyCmd::Fact(..) => Undo::Not(LEDGER),
    EconomyCmd::Good(..) => Undo::Not(VIEW),
    EconomyCmd::Quality(..) => Undo::Not(VIEW),
    EconomyCmd::Sell(..) => Undo::Not(LEDGER),
});

/// The Segredos panel plays on a sandbox save of its own (a plain map in memory): nothing of the project changes.
pub const SANDBOX: &str = "moves the own sandbox save of a panel (Segredos, Moradores) in memory; no document or file changes";

table!(secrets_table, SECRETS, crate::secrets_ui::SecretsCmd, {
    SecretsCmd::Reload => Undo::Not(SANDBOX),
    SecretsCmd::Reset => Undo::Not(SANDBOX),
    SecretsCmd::Try(..) => Undo::Not(SANDBOX),
    SecretsCmd::Look(..) => Undo::Not(SANDBOX),
    SecretsCmd::Find(..) => Undo::Not(SANDBOX),
});

table!(residents_table, RESIDENTS, crate::residents_ui::ResidentsCmd, {
    ResidentsCmd::Reload => Undo::Not(SANDBOX),
    ResidentsCmd::Reset => Undo::Not(SANDBOX),
    ResidentsCmd::Hour(..) => Undo::Not(SANDBOX),
    ResidentsCmd::Step(..) => Undo::Not(SANDBOX),
    ResidentsCmd::Day(..) => Undo::Not(SANDBOX),
    ResidentsCmd::State(..) => Undo::Not(SANDBOX),
});

table!(trama_table, TRAMA, crate::trama_ui::TramaCmd, {
    TramaCmd::Reload => Undo::Not(SANDBOX),
    TramaCmd::Reset => Undo::Not(SANDBOX),
    TramaCmd::Deed(..) => Undo::Not(SANDBOX),
    TramaCmd::Talk(..) => Undo::Not(SANDBOX),
    TramaCmd::Error(..) => Undo::Not(SANDBOX),
    TramaCmd::Signs(..) => Undo::Not(SANDBOX),
});

table!(sound_table, SOUND, crate::sound_editor::SoundCmd, {
    SoundCmd::Tab(..) => Undo::Not(VIEW),
    SoundCmd::Section(..) => Undo::Not(VIEW),
    SoundCmd::Select(..) => Undo::Not(VIEW),
    SoundCmd::Edit(..) => Undo::Not(LIFE),
    SoundCmd::Refresh => Undo::Not(VIEW),
    SoundCmd::Target(..) => Undo::Not(VIEW),
    SoundCmd::File(..) => Undo::Not(RECORDING),
    SoundCmd::Play => Undo::Not(RECORDING),
    SoundCmd::Stop => Undo::Not(RECORDING),
    SoundCmd::Walls(..) => Undo::Not(VIEW),
    SoundCmd::Hrtf(..) => Undo::Not(VIEW),
    SoundCmd::Space(..) => Undo::Not(VIEW),
    SoundCmd::State(..) => Undo::Not(VIEW),
    SoundCmd::Pad(..) => Undo::Not(VIEW),
    SoundCmd::Knob(..) => Undo::Not(VIEW),
    SoundCmd::Source(..) => Undo::Not(VIEW),
    SoundCmd::Verb(..) => Undo::Not(RECORDING),
    SoundCmd::Record => Undo::Not(RECORDING),
    SoundCmd::StopRecord => Undo::Not(RECORDING),
    SoundCmd::PlayRecording => Undo::Not(RECORDING),
});

table!(debug_table, DEBUG, crate::debug_ui::DebugCmd, {
    DebugCmd::Attach => Undo::Not(RUN),
    DebugCmd::Detach => Undo::Not(RUN),
    DebugCmd::Continue => Undo::Not(RUN),
    DebugCmd::StepOver => Undo::Not(RUN),
    DebugCmd::StepIn => Undo::Not(RUN),
    DebugCmd::StepOut => Undo::Not(RUN),
    DebugCmd::Pause => Undo::Not(RUN),
    DebugCmd::Frame(..) => Undo::Not(RUN),
    DebugCmd::Thread(..) => Undo::Not(RUN),
    DebugCmd::ToggleBreakpoint { .. } => Undo::Not(RUN),
    DebugCmd::ClearBreakpoints => Undo::Not(RUN),
    DebugCmd::GotoBreakpoint { .. } => Undo::Not(RUN),
    DebugCmd::RemoveBreakpoint { .. } => Undo::Not(RUN),
    DebugCmd::AddWatch(..) => Undo::Not(RUN),
    DebugCmd::RemoveWatch(..) => Undo::Not(RUN),
    DebugCmd::Repl(..) => Undo::Not(RUN),
    DebugCmd::ClearRepl => Undo::Not(RUN),
    DebugCmd::RunTests(..) => Undo::Not(RUN),
    DebugCmd::RerunTest(..) => Undo::Not(RUN),
    DebugCmd::OpenAt { .. } => Undo::Not(RUN),
});

table!(history_table, HISTORY, crate::history_ui::HistoryCmd, {
    HistoryCmd::UndoProject => Undo::Not(META),
    HistoryCmd::RedoProject => Undo::Not(META),
    HistoryCmd::Jump(..) => Undo::Not(META),
    HistoryCmd::Tab(..) => Undo::Not(VIEW),
    HistoryCmd::ShowFile(..) => Undo::Not(VIEW),
    HistoryCmd::Preview(..) => Undo::Not(VIEW),
    HistoryCmd::Restore(..) => Undo::Doc,
    HistoryCmd::Recover(..) => Undo::Delegates,
});

table!(recover_table, RECOVER, crate::history_ui::RecoverCmd, {
    RecoverCmd::Pick(..) => Undo::Not(VIEW),
    RecoverCmd::Restore(..) => Undo::Doc,
    RecoverCmd::Discard(..) => Undo::Not(SAVE),
    RecoverCmd::RestoreAll => Undo::Doc,
    RecoverCmd::DiscardAll => Undo::Not(SAVE),
    RecoverCmd::Later => Undo::Not(VIEW),
});

table!(export_table, EXPORT, crate::export_ui::ExportCmd, {
    ExportCmd::Show => Undo::Not(VIEW),
    ExportCmd::Set(..) => Undo::Project,
    ExportCmd::Commit => Undo::Project,
    ExportCmd::Target(..) => Undo::Project,
    ExportCmd::Zip(..) => Undo::Project,
    ExportCmd::Bump(..) => Undo::Project,
    ExportCmd::Prune(..) => Undo::Project,
    ExportCmd::Strip(..) => Undo::Project,
    ExportCmd::BumpBuild => Undo::Project,
    ExportCmd::GenerateIcns => Undo::Project,
    ExportCmd::Pick(..) => Undo::Not(ASKS),
    ExportCmd::Section(..) => Undo::Not(VIEW),
    ExportCmd::ToggleDropped => Undo::Not(VIEW),
    ExportCmd::Refresh => Undo::Not(VIEW),
    ExportCmd::Start => Undo::Not(RUN),
    ExportCmd::Cancel => Undo::Not(RUN),
    ExportCmd::Reveal => Undo::Not(RUN),
    ExportCmd::RevealBuild(..) => Undo::Not(RUN),
    ExportCmd::Run => Undo::Not(RUN),
    ExportCmd::Install => Undo::Not(RUN),
    ExportCmd::EditManifest => Undo::Not(VIEW),
});

table!(market_table, MARKET, crate::market_ui::MarketCmd, {
    MarketCmd::Tab(..) => Undo::Not(VIEW),
    MarketCmd::Search(..) => Undo::Not(VIEW),
    MarketCmd::Kind(..) => Undo::Not(VIEW),
    MarketCmd::Tag(..) => Undo::Not(VIEW),
    MarketCmd::Open(..) => Undo::Not(VIEW),
    MarketCmd::Show(..) => Undo::Not(VIEW),
    MarketCmd::Install { .. } => Undo::Not(ASKS),
    MarketCmd::Update(..) => Undo::Not(ASKS),
    MarketCmd::Remove(..) => Undo::Not(ASKS),
    MarketCmd::Run => Undo::Project,
    MarketCmd::Confirm => Undo::Not(ASKS),
    MarketCmd::Decline => Undo::Not(VIEW),
});

/// Every enum with its table: `(enum, rows)`.
pub const TABLES: &[(&str, &[(&str, Undo)])] = &[
    ("StudioCommand", STUDIO),
    ("SceneCmd", SCENE),
    ("UiCmd", UI),
    ("InputCmd", INPUT),
    ("DataCmd", DATA),
    ("GraphTabCmd", GRAPH),
    ("AssetCmd", ASSET),
    ("ViewportCmd", VIEWPORT),
    ("DockCmd", DOCK),
    ("ConsoleCmd", CONSOLE),
    ("LiveCmd", LIVE),
    ("GameCmd", GAME),
    ("BuildCmd", BUILD),
    ("ProfilerCmd", PROFILER),
    ("SoundCmd", SOUND),
    ("EconomyCmd", ECONOMY),
    ("SecretsCmd", SECRETS),
    ("ResidentsCmd", RESIDENTS),
    ("TramaCmd", TRAMA),
    ("DebugCmd", DEBUG),
    ("HistoryCmd", HISTORY),
    ("RecoverCmd", RECOVER),
    ("MarketCmd", MARKET),
    ("ExportCmd", EXPORT),
];

/// An extension edits through the document manager inside one call: one group of the documents it
/// touched (`Linked`), or of the project when it makes files (the generator, `create_asset`).
pub const EXT_EDIT: &str = "runs an extension's function; every edit it makes goes through the document manager as one group";

table!(ext_table, EXT, crate::ext_ui::ExtCmd, {
    crate::ext_ui::ExtCmd::Run { .. } => Undo::Linked,
    crate::ext_ui::ExtCmd::Event { .. } => Undo::Linked,
    crate::ext_ui::ExtCmd::Generate { .. } => Undo::Not(ASKS),
    crate::ext_ui::ExtCmd::SetLayer { .. } => Undo::Not(VIEW),
    crate::ext_ui::ExtCmd::ToggleLayer { .. } => Undo::Not(VIEW),
    crate::ext_ui::ExtCmd::Gen(..) => Undo::Project,
    crate::ext_ui::ExtCmd::SetTool(..) => Undo::Not(VIEW),
    crate::ext_ui::ExtCmd::Pointer { .. } => Undo::Linked,
    crate::ext_ui::ExtCmd::Redraw => Undo::Not(VIEW),
    crate::ext_ui::ExtCmd::Hook { .. } => Undo::Linked,
    crate::ext_ui::ExtCmd::Enable { .. } => Undo::Not("a per-machine project setting (.prism/extensions.toml), not a file of the project"),
    crate::ext_ui::ExtCmd::Approve { .. } => Undo::Not("a per-machine project setting (.prism/extensions.toml), not a file of the project"),
});
