//! The visual UI editor (U2): a `.ui.ron` in its own tab.
//!
//! | Module | What |
//! |---|---|
//! | [`model`] | the editor's state, [`model::UiCmd`] and what each does to the files |
//! | `canvas` | the document drawn to the tab's own render target, the boxes it lays out, the pointer |
//! | `view` | the tab: toolbar, palette, canvas surface and overlays, side panels |

pub mod canvas;
pub mod model;
pub mod panel;
pub mod style;
pub mod view;

use bevy::prelude::App;

/// Registers the UI editor: the canvas world, the tab and the panel's controls.
pub fn plugin(app: &mut App) {
    canvas::plugin(app);
    panel::plugin(app);
    view::plugin(app);
    style::plugin(app);
}
