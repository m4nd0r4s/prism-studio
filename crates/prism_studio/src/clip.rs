//! The clipboard of Details (D1): the system clipboard as text, tagged on its first line
//! (`prism:component Type`, `prism:value`), so it also pastes into an editor or a chat. A mirror
//! kept in the process answers when the system has none (a headless run, a failed read), and the
//! scripted check keeps off the real clipboard (`ClipMirror::system`).

use bevy::prelude::*;

/// What the Studio last copied, and whether the system clipboard is used as well.
#[derive(Resource, Debug)]
pub struct ClipMirror {
    /// The last text copied here.
    pub text: String,
    /// Also write and read the system clipboard.
    pub system: bool,
}

impl Default for ClipMirror {
    fn default() -> Self {
        Self {
            text: String::new(),
            system: true,
        }
    }
}

/// Copies `text`.
pub fn write(world: &mut World, text: &str) {
    let system = {
        let mut m = world.get_resource_or_insert_with(ClipMirror::default);
        m.text = text.to_string();
        m.system
    };
    if system && let Some(mut cb) = world.get_resource_mut::<bevy::clipboard::Clipboard>() {
        let _ = cb.set_text(text.to_string());
    }
}

/// The text on the clipboard (empty when there is none).
pub fn read(world: &mut World) -> String {
    let (mirror, system) = world
        .get_resource::<ClipMirror>()
        .map_or((String::new(), true), |m| (m.text.clone(), m.system));
    if system
        && let Some(mut cb) = world.get_resource_mut::<bevy::clipboard::Clipboard>()
        && let Some(Ok(t)) = cb.fetch_text().poll_result()
        && !t.is_empty()
    {
        return t;
    }
    mirror
}
