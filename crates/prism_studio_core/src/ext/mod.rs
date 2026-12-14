//! Editor extensions (K2): Gobo scripts that extend the Studio, in a sandboxed VM.
//!
//! A package of kind `editor-tool` has an `editor/` folder (`[contents] editor = "editor/"`) whose
//! `main.gobo` declares `fn activate()`. That function registers what the extension adds, with the
//! `editor` module (see [`api`]): commands, panels, viewport tools, asset kinds, generators and
//! hooks. The guide is `docs/extensions.md`.
//!
//! | Module | What |
//! |---|---|
//! | [`host`] | [`ExtHost`]: a VM per extension, budgets, hot reload, problems |
//! | [`ctx`] | [`ExtCtx`]: the context of a VM, the registrations, what a call produced |
//! | [`api`] | the `editor` and `ui` host modules, and their `.goboi` for the language server |
//! | [`perm`] | the capabilities (`fs:outside-project`, `net`, `process`) and their check |
//! | [`widget`] | the widget tree the `ui` builders make |

pub mod api;
pub mod ctx;
pub mod host;
pub mod perm;
pub mod settings;
pub mod widget;

pub use ctx::{Effect, Env, ExtCtx, Gizmo, Out, Registrations, Shape};
pub use host::{CallResult, ExtHost, ExtProblem, Extension, Settings, Status};
pub use perm::Perms;

/// The `main.gobo` of `prism pkg new --kind editor-tool`.
pub const TEMPLATE_MAIN: &str = r#"// {id}: an editor extension. `activate` runs once when the extension loads (and again when you
// save this file: it reloads by itself). Everything the extension adds is registered here.
// The guide is docs/extensions.md; hover any `editor::` function for its documentation.
use editor
use ui
use ui::Widget

fn activate() {
    editor::command("hello", "Hello from {id}", "hello")
    editor::command_menu("hello", "Tools/Hello")
    editor::panel("hello", "Hello", "hello_panel")
}

// A command: one undo step. Select an entity and rename it.
fn hello() {
    let doc = editor::active_document()
    for id in editor::selection() {
        editor::rename(doc, id, "Hello")
    }
    editor::toast("Hello!")
}

// A panel: built with the `ui` module, built again when the extension's state changes.
fn hello_panel() -> Widget {
    let n = editor::state_int("clicks", 0)
    ui::column("gap: 8; padding: 12", [
        ui::text("Clicked {n} times", ""),
        ui::button("Click", "id: click; on_click: clicked"),
    ])
}

fn clicked() {
    editor::set_state_int("clicks", editor::state_int("clicks", 0) + 1)
}
"#;
