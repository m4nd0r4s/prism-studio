//! The Studio's shared field widgets (UX2a).
//!
//! The controls themselves are Prism's kit (`NumberField`, `VectorField`, `EnumField`,
//! `ToggleField`, `PropertyRow`): the Studio does not fork them. What it adds, once and for every
//! panel that uses them, is in this module:
//!
//! * **Numbers never cut their value.** [`tune_numbers`] picks the decimals a number shows: the
//!   fewest that read back the value (`1`, `5.79`, `-6.125`: no useless zeros), fewer again when
//!   the field is too narrow for the text. The edit text and the tooltip carry the whole value (up
//!   to six decimals); the stored value is never touched by what is displayed.
//! * **Labels elide.** A property row's label column is [`crate::theme::LABEL_W`] wide and the
//!   label shortens with `…` ([`tune_rows`]); a text that is shortened gets its full text as a
//!   tooltip ([`AutoTip`]).
//! * **A search field's placeholder never leaves its box** ([`SearchHint`]).
//! * **Friendly names** ([`friendly_component`], [`friendly_field`]): `PointLight` reads
//!   `Point light`, `max_speed` reads `Max speed`; the raw name goes in the tooltip.
//!
//! The segmented control (up to four choices) and the dropdown (above) are one Prism widget,
//! [`spawn_choice`]; the switch is [`spawn_switch`]; the checkbox is [`spawn_checkbox`] (for lists
//! and matrices, where a switch is too big). Pack panels use these in UX3.

use std::borrow::Cow;

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, token};
use bevy_prism::inspector::widgets::kit::ellipsis::Ellipsis;
use bevy_prism::inspector::widgets::kit::expr::{format_display, format_edit};
use bevy_prism::inspector::widgets::kit::{
    EnumSpec, NumberField, PropertyRow, SearchField, Tooltip, spawn_enum_field, spawn_toggle_field,
};

use crate::theme;

/// Registers the systems of the shared fields.
pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            tune_numbers,
            tune_rows,
            auto_tips,
            search_hints,
            slider_knobs,
        )
            .chain(),
    );
}

// ---- names ------------------------------------------------------------------------------------

/// A component's name as people read it: `PointLight` is `Point light`, `Camera3d` is `Camera 3D`.
/// Names the Studio knows get their own word; the rest are split at the capitals.
pub fn friendly_component(short: &str) -> String {
    let known = match short {
        "Mesh3d" => "Mesh",
        "Mesh2d" => "Mesh 2D",
        "MeshMaterial3d" | "DynamicMaterial3d" | "MeshMaterial2d" => "Material",
        "Camera3d" => "Camera 3D",
        "Camera2d" => "Camera 2D",
        "GlobalTransform" => "Global transform",
        "InheritedVisibility" => "Inherited visibility",
        "ViewVisibility" => "View visibility",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    words(short)
}

/// A field's name as people read it: `max_speed` is `Max speed`, `hp` stays `Hp`.
pub fn friendly_field(name: &str) -> String {
    let w = if name.contains('_') || name.contains(' ') {
        name.replace('_', " ")
    } else {
        words(name)
    };
    sentence(&w)
}

/// `PointLight` to `Point light`; a trailing `3d` or `2d` becomes `3D` or `2D`.
fn words(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i + 1);
        let boundary = match prev {
            Some(p) if ch.is_uppercase() => {
                p.is_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_uppercase() && next.is_some_and(|n| n.is_lowercase()))
            }
            Some(p) if ch.is_ascii_digit() => p.is_alphabetic(),
            _ => false,
        };
        if boundary {
            out.push(' ');
        }
        out.push(if boundary && ch.is_uppercase() {
            ch.to_ascii_lowercase()
        } else {
            *ch
        });
    }
    let out = out.replace(" 3d", " 3D").replace(" 2d", " 2D");
    sentence(&out)
}

fn sentence(s: &str) -> String {
    let mut cs = s.chars();
    match cs.next() {
        Some(f) => f.to_uppercase().collect::<String>() + cs.as_str(),
        None => String::new(),
    }
}

// ---- numbers ----------------------------------------------------------------------------------

/// One character of the small monospace face, logical px (12 px JetBrains Mono).
pub const MONO_W: f32 = 7.4;

/// The most decimals a number field was made to show (what its spec said at spawn).
#[derive(Component, Clone, Copy, Debug)]
pub struct NumberMax(pub usize);

/// The decimals that write `v` with no useless zeros, at most `max`: `1.0` is 0, `5.79` is 2.
pub fn trimmed_precision(v: f64, max: usize) -> usize {
    let s = format!("{v:.max$}");
    match s.split_once('.') {
        Some((_, d)) => d.trim_end_matches('0').len(),
        None => 0,
    }
}

/// The decimals a field of `width` logical px shows `v` with: as `trimmed_precision` says, fewer
/// while the text would not fit. `chars_w` is one character's width.
pub fn fitted_precision(
    v: f64,
    max: usize,
    angle: bool,
    unit_chars: usize,
    width: f32,
    chars_w: f32,
) -> usize {
    let shown = if angle { v.to_degrees() } else { v };
    let mut p = trimmed_precision(shown, max);
    if width <= 1.0 {
        return p;
    }
    // padding (8 + 8), the tick, and the unit with its gap
    let unit = if unit_chars > 0 {
        4.0 + unit_chars as f32 * 6.0
    } else {
        0.0
    };
    let room = width - 18.0 - unit;
    let fit = (room / chars_w).floor().max(1.0) as usize;
    while p > 0 && format_display(v, p, angle).chars().count() > fit {
        p -= 1;
    }
    p
}

/// Sets the decimals of every number field from its value and its width, and its tooltip to the
/// whole value when the display is rounded.
#[allow(clippy::type_complexity)]
fn tune_numbers(
    mut commands: Commands,
    mut fields: Query<(
        Entity,
        &mut NumberField,
        &ComputedNode,
        Option<&NumberMax>,
        Option<&Tooltip>,
    )>,
) {
    let chars_w = MONO_W;
    for (e, mut f, node, max, tip) in &mut fields {
        let Some(max) = max else {
            let p = f.spec.precision;
            commands.entity(e).try_insert(NumberMax(p));
            continue;
        };
        if f.is_editing() || f.is_scrubbing() {
            continue;
        }
        let (value, angle, integer) = (f64::from(f.value), f.spec.angle, f.spec.integer);
        let want = if integer {
            0
        } else {
            let unit = f.spec.unit.map_or(0, |u| u.chars().count());
            fitted_precision(
                value,
                max.0,
                angle,
                unit,
                node.size().x * node.inverse_scale_factor(),
                chars_w,
            )
        };
        if f.spec.precision != want {
            f.spec.precision = want;
        }
        // the whole value, when what shows is rounded
        let shown = format_display(value, want, angle);
        let full = format_edit(value, angle);
        let rounded = shown.parse::<f64>().ok() != full.parse::<f64>().ok();
        match (rounded, tip) {
            (true, Some(t)) if t.title.starts_with(&full) => {}
            (true, _) => {
                let unit = f.spec.unit.unwrap_or_default();
                commands.entity(e).try_insert(
                    Tooltip::new(format!("{full}{unit}"))
                        .body("The whole value. Drag to change it, click to type."),
                );
            }
            (false, Some(_)) => {
                commands.entity(e).try_remove::<Tooltip>();
            }
            (false, None) => {}
        }
    }
}

// ---- rows -------------------------------------------------------------------------------------

/// A property row the Studio has already tuned.
#[derive(Component)]
struct RowTuned;

/// Gives every property row the Studio's label column and makes the label elide.
#[allow(clippy::type_complexity)]
fn tune_rows(
    mut commands: Commands,
    rows: Query<(Entity, &Children), (With<PropertyRow>, Without<RowTuned>)>,
    children: Query<&Children>,
    mut labels: Query<(&Ellipsis, &mut Node)>,
) {
    for (row, kids) in &rows {
        commands.entity(row).try_insert(RowTuned);
        let Some(line) = kids.first() else { continue };
        let Ok(line_kids) = children.get(*line) else {
            continue;
        };
        for k in line_kids.iter() {
            if let Ok((_, mut node)) = labels.get_mut(k)
                && node.width == Val::Percent(38.0)
            {
                node.width = Val::Percent(36.0);
                node.min_width = Val::Px(theme::LABEL_W);
                node.max_width = Val::Px(160.0);
                node.flex_shrink = 0.0;
            }
        }
    }
}

// ---- tooltips of shortened text ---------------------------------------------------------------

/// A text with an [`Ellipsis`] that says its whole text as a tooltip, but only while it is cut.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct AutoTip;

fn auto_tips(
    mut commands: Commands,
    texts: Query<(Entity, &Ellipsis, Option<&Tooltip>), With<AutoTip>>,
) {
    for (e, el, tip) in &texts {
        match (el.is_shortened(), tip) {
            (true, Some(t)) if t.title == el.full => {}
            (true, _) => {
                commands.entity(e).try_insert(Tooltip::new(el.full.clone()));
            }
            (false, Some(_)) => {
                commands.entity(e).try_remove::<Tooltip>();
            }
            (false, None) => {}
        }
    }
}

// ---- search placeholders ----------------------------------------------------------------------

/// What a search field says when it is empty, in the sizes it can: the placeholder never leaves
/// the field. Put it on the field's root (the entity of the [`SearchField`]).
#[derive(Component, Clone, Debug)]
pub struct SearchHint {
    /// With room: `Search entities…`.
    pub full: Cow<'static, str>,
    /// With less room: `Search`.
    pub short: Cow<'static, str>,
}

impl SearchHint {
    /// A hint.
    pub fn new(full: impl Into<Cow<'static, str>>, short: impl Into<Cow<'static, str>>) -> Self {
        Self {
            full: full.into(),
            short: short.into(),
        }
    }

    /// What fits in `width` logical px (the field's box): the full text, the short one, or none
    /// (the magnifier alone).
    pub fn fit(&self, width: f32) -> &str {
        // padding, magnifier and its gap, the clear button's room
        let room = |chars: usize| 9.0 + 14.0 + 7.0 + chars as f32 * 6.6 + 7.0 + 22.0;
        if width >= room(self.full.chars().count()) {
            &self.full
        } else if width >= room(self.short.chars().count()) {
            &self.short
        } else {
            ""
        }
    }
}

fn search_hints(
    theme: Res<PrismTheme>,
    fields: Query<(Entity, &SearchHint, &ComputedNode), With<SearchField>>,
    children: Query<&Children>,
    mut texts: Query<(&mut Text, &TextColor), Without<bevy::text::EditableText>>,
) {
    let tertiary = theme.color(token::TEXT_TERTIARY);
    for (e, hint, node) in &fields {
        let width = node.size().x * node.inverse_scale_factor();
        if width <= 1.0 {
            continue;
        }
        let want = hint.fit(width);
        let Ok(kids) = children.get(e) else { continue };
        for k in kids.iter() {
            if let Ok((mut t, c)) = texts.get_mut(k)
                && c.0 == tertiary
                && t.0 != want
            {
                t.0 = want.to_string();
            }
        }
    }
}

// ---- sliders ----------------------------------------------------------------------------------

/// A Feathers slider that shows a **visible track and a handle**: the track is the slider's own
/// bar (the green fill on the field's colour) and [`slider_knobs`] adds a round handle that
/// follows the value. Put it on the slider entity; the handle is its child.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct StudioSlider;

/// The handle of a [`StudioSlider`].
#[derive(Component, Clone, Copy, Debug)]
pub struct SliderKnob(Entity);

/// Width of the handle.
const KNOB: f32 = 12.0;

#[allow(clippy::type_complexity)]
fn slider_knobs(
    mut commands: Commands,
    theme: Res<PrismTheme>,
    sliders: Query<
        (
            Entity,
            &bevy::ui_widgets::SliderValue,
            Option<&bevy::ui_widgets::SliderRange>,
            &ComputedNode,
            Option<&SliderKnob>,
        ),
        With<StudioSlider>,
    >,
    mut knobs: Query<&mut Node, Without<StudioSlider>>,
) {
    for (e, value, range, node, knob) in &sliders {
        let Some(knob) = knob else {
            let k = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Percent(50.0),
                        margin: UiRect::top(Val::Px(-KNOB / 2.0)),
                        left: Val::Px(0.0),
                        width: Val::Px(KNOB),
                        height: Val::Px(KNOB),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme.color(token::TEXT_PRIMARY)),
                    BorderColor::all(theme.color(token::SURFACE_BASE)),
                    bevy_prism::inspector::widgets::kit::common::inert(),
                    ChildOf(e),
                ))
                .id();
            commands.entity(e).try_insert(SliderKnob(k));
            continue;
        };
        let (lo, hi) = range.map_or((0.0, 1.0), |r| (r.start(), r.end()));
        let t = if hi > lo {
            ((value.0 - lo) / (hi - lo)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let width = node.size().x * node.inverse_scale_factor();
        let want = Val::Px(t * (width - KNOB).max(0.0));
        if let Ok(mut n) = knobs.get_mut(knob.0)
            && n.left != want
        {
            n.left = want;
        }
    }
}

// ---- the widgets pack panels use --------------------------------------------------------------

/// A choice: a **segmented control** for up to four options, a **dropdown** above that. The change
/// is a `ValueChange<usize>` on the returned entity.
pub fn spawn_choice(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: impl Into<Cow<'static, str>>,
    options: impl IntoIterator<Item = impl Into<Cow<'static, str>>>,
    selected: usize,
) -> Entity {
    let spec = EnumSpec::new(options);
    spawn_enum_field(c, theme, parent, id, spec, selected)
}

/// A switch (a property that is on or off). The change is a `ValueChange<bool>` on the entity.
pub fn spawn_switch(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: impl Into<Cow<'static, str>>,
    on: bool,
) -> Entity {
    spawn_toggle_field(c, theme, parent, id, on, None, Pillar::Tools)
}

/// A checkbox: a square that shows a tick when on, for a list or a matrix of many. It is an
/// [`crate::ui::ActionRow`]: a click sends `Activate` to it, and the component the caller adds
/// says what that does. [`set_checkbox`] draws the state.
#[derive(Component, Clone, Copy, Debug)]
pub struct Checkbox {
    /// The tick glyph's entity.
    pub tick: Entity,
    /// On or off.
    pub on: bool,
}

/// Spawns a checkbox under `parent`.
pub fn spawn_checkbox(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: impl Into<Cow<'static, str>>,
    on: bool,
) -> Entity {
    let b = crate::ui::action_row(
        c,
        theme,
        parent,
        Node {
            width: Val::Px(16.0),
            height: Val::Px(16.0),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
    );
    let tick = crate::ui::icon(c, theme, b, Icon::Check, 11.0, token::TEXT_ON_ACCENT);
    c.entity(b).insert((
        Checkbox { tick, on },
        crate::ui::tid(id),
        BackgroundColor(if on {
            theme.color(token::ACCENT_TOOLS)
        } else {
            Color::NONE
        }),
        BorderColor::all(if on {
            theme.color(token::ACCENT_TOOLS)
        } else {
            theme.color(token::BORDER_STRONG)
        }),
    ));
    if !on {
        c.entity(tick).insert(Visibility::Hidden);
    }
    b
}

/// Draws a checkbox's state.
pub fn set_checkbox(
    theme: &PrismTheme,
    cb: &mut Checkbox,
    bg: &mut BackgroundColor,
    border: &mut BorderColor,
    tick: &mut Visibility,
    on: bool,
) {
    cb.on = on;
    bg.0 = if on {
        theme.color(token::ACCENT_TOOLS)
    } else {
        Color::NONE
    };
    *border = BorderColor::all(if on {
        theme.color(token::ACCENT_TOOLS)
    } else {
        theme.color(token::BORDER_STRONG)
    });
    *tick = if on {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_and_fields_read_as_words() {
        assert_eq!(friendly_component("PointLight"), "Point light");
        assert_eq!(friendly_component("Mesh3d"), "Mesh");
        assert_eq!(friendly_component("DynamicMaterial3d"), "Material");
        assert_eq!(friendly_component("Camera3d"), "Camera 3D");
        assert_eq!(friendly_component("RigidBody"), "Rigid body");
        assert_eq!(friendly_component("Enemy"), "Enemy");
        assert_eq!(friendly_component("Transform"), "Transform");
        assert_eq!(friendly_field("max_speed"), "Max speed");
        assert_eq!(friendly_field("translation"), "Translation");
        assert_eq!(friendly_field("hx"), "Hx");
        assert_eq!(friendly_field("fovY"), "Fov y");
    }

    #[test]
    fn useless_zeros_go_and_the_value_stays_whole_in_the_edit_text() {
        assert_eq!(trimmed_precision(1.0, 3), 0);
        assert_eq!(trimmed_precision(5.79, 3), 2);
        assert_eq!(trimmed_precision(-6.125, 3), 3);
        assert_eq!(trimmed_precision(0.5, 3), 1);
        assert_eq!(trimmed_precision(0.0004, 3), 0);
        // the edit text is the whole value (six decimals), whatever the display shows
        assert_eq!(format_edit(5.790123, false), "5.790123");
        assert_eq!(format_display(5.790123, 2, false), "5.79");
    }

    #[test]
    fn a_narrow_field_loses_decimals_before_it_cuts_the_value() {
        // 12 px mono: 7.4 px a character; 64 px minus 18 of padding leaves 6 characters
        let w = 64.0;
        let p = fitted_precision(-12.3456, 3, false, 0, w, 7.4);
        let shown = format_display(-12.3456, p, false);
        assert!(shown.chars().count() <= 6, "{shown}");
        // wide enough: the three decimals stay
        assert_eq!(fitted_precision(-12.3456, 3, false, 0, 120.0, 7.4), 3);
        // an angle is trimmed in degrees
        assert_eq!(
            fitted_precision(std::f64::consts::FRAC_PI_2, 1, true, 1, 120.0, 7.4),
            0
        );
    }

    #[test]
    fn the_search_hint_gives_way_to_the_width() {
        let h = SearchHint::new("Search entities…", "Search");
        assert_eq!(h.fit(300.0), "Search entities…");
        assert_eq!(h.fit(110.0), "Search");
        assert_eq!(h.fit(60.0), "");
    }
}
