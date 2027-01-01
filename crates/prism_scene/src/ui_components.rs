//! The components of the widgets in a UI document (G3+U1): what `"UiWidget": (kind: Button, ..)` and
//! the state of a slider or a toggle are in a world. They are plain reflected data; the systems that
//! make them work (clicks, dragging, bindings, style states) are the game's, in `bevy_gobo_ui`.
//! The Studio registers them too, so Properties lists and edits them like any component.

use bevy::prelude::*;

/// What a widget is (the file's `kind:`).
#[derive(Reflect, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiKind {
    /// A box.
    #[default]
    Panel,
    /// Text.
    Text,
    /// A clickable box.
    Button,
    /// A picture.
    Image,
    /// A draggable value.
    Slider,
    /// An on/off switch.
    Toggle,
    /// A bar showing a fraction.
    Progress,
    /// Rows of text.
    List,
    /// Editable text.
    TextInput,
    /// A scrolling box.
    Scroll,
}

/// Every widget carries this: its kind, its style class and the controller methods its events call.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiWidget {
    /// What it is.
    pub kind: UiKind,
    /// Style classes (space separated), after the kind's own (`button`).
    pub class: String,
    /// The controller method a click calls.
    pub on_click: String,
    /// The controller method a change (slider, toggle, text input) calls.
    pub on_change: String,
    /// Text that is the world's own writing (a book, a note, a seal, calligraphy): the readable font
    /// never replaces it, however it is asked for. Holds for the widgets below it too.
    pub diegetic: bool,
    /// Text of this widget shows in the readable font while Shift is held over it (or always, when the
    /// player asked for that). On by default; `false` keeps the game's own font.
    pub readable_on_shift: bool,
}

impl Default for UiWidget {
    fn default() -> Self {
        UiWidget {
            kind: UiKind::default(),
            class: String::new(),
            on_click: String::new(),
            on_change: String::new(),
            diegetic: false,
            readable_on_shift: true,
        }
    }
}

/// A slider: a value in `min..=max`, dragged along the track.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiSlider {
    /// The smallest value.
    pub min: f32,
    /// The largest value.
    pub max: f32,
    /// The value.
    pub value: f32,
    /// The size of a step (0: continuous).
    pub step: f32,
}

impl Default for UiSlider {
    fn default() -> Self {
        UiSlider {
            min: 0.0,
            max: 1.0,
            value: 0.0,
            step: 0.0,
        }
    }
}

/// An on/off switch.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiToggle {
    /// Is it on?
    pub on: bool,
}

/// A bar that shows a fraction (0 to 1) of its width.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiProgress {
    /// 0 to 1.
    pub value: f32,
}

/// A line of editable text.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiTextInput {
    /// What is typed.
    pub text: String,
    /// Shown while it is empty.
    pub placeholder: String,
}

/// Rows of text, one per item.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiList {
    /// The rows.
    pub items: Vec<String>,
}

/// The colours a widget has while the pointer is over it, pressed on it, or it is disabled (from the
/// style's `hover`, `pressed` and `disabled`).
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiStates {
    /// Background while hovered.
    pub hover_bg: Option<Color>,
    /// Background while pressed.
    pub pressed_bg: Option<Color>,
    /// Background while disabled.
    pub disabled_bg: Option<Color>,
    /// Text colour while hovered.
    pub hover_text: Option<Color>,
    /// Text colour while pressed.
    pub pressed_text: Option<Color>,
    /// Text colour while disabled.
    pub disabled_text: Option<Color>,
    /// Border colour while hovered (the style's `hover: (border_color: ..)`).
    pub hover_border: Option<Color>,
    /// Border colour while pressed.
    pub pressed_border: Option<Color>,
    /// Border colour while disabled.
    pub disabled_border: Option<Color>,
}

/// The full-screen node a UI document is spawned under (what `ui::spawn` returns).
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct UiRoot {
    /// The document it was spawned from, or `"<builder>"`.
    pub path: String,
}

/// Registers the widget components in an app's type registry (the spawner finds them there).
pub fn register(app: &mut App) {
    app.register_type::<UiKind>()
        .register_type::<UiWidget>()
        .register_type::<UiSlider>()
        .register_type::<UiToggle>()
        .register_type::<UiProgress>()
        .register_type::<UiTextInput>()
        .register_type::<UiList>()
        .register_type::<UiStates>()
        .register_type::<UiRoot>();
}
