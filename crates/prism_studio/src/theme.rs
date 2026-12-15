//! The Studio's one visual system (UX2a): the tokens the Studio's own UI reads, and the theme it
//! puts on Prism's panels.
//!
//! The rules, in one place:
//!
//! * **Green** (`accent.tools`) is the primary action and the *active* state, nothing else.
//! * **Selection** is a neutral blue-grey (`selection.fill`): a selected row, a selected
//!   thumbnail. Never green.
//! * A **prefab instance** is an icon and a blue name ([`INSTANCE`]), never a green row.
//! * **Yellow and orange** mean a warning (`status.warning`), nothing else.
//! * **Scrollbars** are thin and grey; **filter chips** show on (filled) against off (outlined).
//!
//! Prism's panels (Materials, Nodes, VFX, Compute, the Details control set) draw with
//! `PrismTheme`'s palette and Feathers' `UiTheme`. Both are Prism's public theme API, so the Studio
//! does not edit Prism: at start it replaces the palette with [`palette`] (the same tokens, other
//! values) and rebuilds Feathers' theme from it with [`props`]. What a panel hard-codes instead of
//! reading a token cannot be reached from here; those are Prism beads.

use std::collections::HashMap;

use bevy::color::Alpha;
use bevy::feathers::theme::{SemanticToken, ThemeProps, ThemeToken, UiTheme};
use bevy::feathers::tokens;
use bevy::prelude::*;
use bevy_prism::inspector::theme::{Palette, PrismTheme, theme_props, token};

/// The height of a field and of a property row's control (Prism's comfortable `field`).
pub const ROW_H: f32 = 26.0;
/// The height of a list row (Hierarchy, Assets list).
pub const LIST_ROW_H: f32 = 24.0;
/// The label column of a property row, in logical px. A label longer than this elides with `…`
/// and its full text is the tooltip.
pub const LABEL_W: f32 = 92.0;
/// The gap between the parts of one row.
pub const GAP: f32 = 6.0;
/// The gap between rows and between a header and its rows.
pub const ROW_GAP: f32 = 2.0;
/// The inner padding of a panel (left and right).
pub const PAD: f32 = 12.0;
/// The radius of a field, a chip and a button.
pub const RADIUS: f32 = 5.0;
/// The radius of a card, a menu and a toast.
pub const RADIUS_CARD: f32 = 8.0;
/// The height of a dock's or a document's tab strip.
pub const STRIP_H: f32 = 32.0;
/// The width of a scrollbar's track.
pub const SCROLL_W: f32 = 6.0;

/// The primary action and the active state.
pub const PRIMARY: &str = "#35d399";
/// The name of a prefab instance.
pub const INSTANCE: ThemeToken = token::STATUS_INFO;

/// The Studio's palette: Prism's tokens with the Studio's values.
pub fn palette() -> Palette {
    let green = PRIMARY;
    let o: HashMap<String, String> = [
        // one accent for every pillar: the panels stop telling Materials from VFX by colour, and
        // yellow is left to warnings
        ("accent.tools", green),
        ("accent.graph", green),
        ("accent.materials", green),
        ("accent.compute", green),
        ("accent.vfx", green),
        ("accent.tools.dim", "#35d39924"),
        ("accent.graph.dim", "#35d39924"),
        ("accent.materials.dim", "#35d39924"),
        ("accent.compute.dim", "#35d39924"),
        ("accent.vfx.dim", "#35d39924"),
        ("accent.tools.strong", "#4fe0ad"),
        ("accent.graph.strong", "#4fe0ad"),
        ("accent.materials.strong", "#4fe0ad"),
        ("accent.compute.strong", "#4fe0ad"),
        ("accent.vfx.strong", "#4fe0ad"),
        // selection and focus: neutral blue-grey, never the accent
        ("selection.fill", "#8fa4cf38"),
        ("focus.ring", "#9db4e0"),
        ("minimap.view", "#9db4e0"),
        ("marquee.fill", "#8fa4cf1f"),
        ("marquee.border", "#9db4e0e6"),
        // text on the green: dark
        ("text.on_accent", "#08251a"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    Palette::new(&o).expect("the Studio's overrides are Prism's tokens")
}

/// The Feathers theme for `palette`: Prism's assignments, with grey scrollbars on top.
pub fn props(palette: &Palette) -> ThemeProps {
    let mut p = theme_props(palette);
    let thumb = SemanticToken::new_static("studio.scroll.thumb");
    let thumb_hover = SemanticToken::new_static("studio.scroll.thumb.hover");
    let track = SemanticToken::new_static("studio.scroll.track");
    p.semantic_base
        .insert(thumb.clone(), Color::srgba(0.62, 0.66, 0.74, 0.34));
    p.semantic_base
        .insert(thumb_hover.clone(), Color::srgba(0.72, 0.76, 0.84, 0.6));
    p.semantic_base.insert(track.clone(), Color::NONE);
    p.token_assignments.insert(tokens::SCROLLBAR_THUMB, thumb);
    p.token_assignments
        .insert(tokens::SCROLLBAR_THUMB_HOVER, thumb_hover);
    p.token_assignments.insert(tokens::SCROLLBAR_BG, track);
    p
}

/// Puts the Studio's palette on Prism's theme and Feathers' (once, at start).
pub fn plugin(app: &mut App) {
    let palette = palette();
    let props = props(&palette);
    if let Some(mut theme) = app.world_mut().get_resource_mut::<PrismTheme>() {
        theme.set_palette(palette);
    }
    app.insert_resource(UiTheme(props));
}

/// A colour of the theme with an alpha, for the translucent fills of chips.
pub fn dim(theme: &PrismTheme, t: ThemeToken, a: f32) -> Color {
    theme.color(t).with_alpha(a)
}

/// The solid selection colour (blue-grey), for rows that draw their own fill.
pub fn selection() -> Color {
    Color::srgb_u8(0x32, 0x3a, 0x4c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_is_valid_and_green_is_the_only_accent() {
        let p = palette();
        let g = p.color(token::ACCENT_TOOLS);
        assert_eq!(p.color(token::ACCENT_GRAPH), g);
        assert_eq!(p.color(token::ACCENT_MATERIALS), g);
        assert_ne!(p.color(token::SELECTION_FILL), g);
        // warnings keep their own colour
        assert_ne!(p.color(token::STATUS_WARNING), g);
    }
}
