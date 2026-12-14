//! The graph editor (I7): a `.pgraph` (a shader graph) as boxes, pins and wires in a document tab.
//!
//! | Module | What |
//! |---|---|
//! | [`model`] | the editor's state, [`model::GraphCmd`] and what each does to the document |
//! | `view` | the tab: the canvas (pan, zoom, drag, wires), the add-node menu, Properties, the preview |
//!
//! The format, the type rules and the palette are Prism's (`prism_nodes`), reached through
//! `prism_studio_core::graph_edit`; every edit is one text edit of the document, so Cmd+Z and
//! Cmd+S are the document's.

pub mod model;
pub mod view;

use bevy::prelude::App;

/// Registers the graph editor's observers and systems.
pub fn plugin(app: &mut App) {
    view::plugin(app);
}
