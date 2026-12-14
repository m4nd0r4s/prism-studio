//! The input editor (U3): a `.input.ron` as an action list, bindings per action and a live test
//! panel, in a document tab.
//!
//! | Module | What |
//! |---|---|
//! | [`model`] | the editor's state, [`model::InputCmd`] and what each does to the files |
//! | `view` | the tab: the action list, the action's bindings, the live panel, Listen |
//!
//! The pure parts (reading the map, every text edit, conflicts, the script rename, the local
//! evaluation) are `prism_studio_core::input_map`.

pub mod form;
pub mod model;
pub mod view;

use bevy::prelude::App;

/// Registers the input editor's observers and systems.
pub fn plugin(app: &mut App) {
    view::plugin(app);
}
