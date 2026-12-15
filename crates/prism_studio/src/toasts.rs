//! How the Studio shows its toasts (the cards are Prism's: `ShowToast`, three at a time, 360 px).
//!
//! What real use showed (Volley, 2026-12): a save, an undo and a delete in a row stacked three
//! cards over the Details panel, and later over the bottom dock's toolbars.
//!
//! - **One routine card.** Information and success are news, not questions: a new one replaces the
//!   one on screen (they share a key), so they never stack. Warnings replace each other the same way.
//!   Errors keep Prism's rule (they stay until dismissed, a repeat is counted, at most three show and
//!   the rest wait for a free slot and stay in the bell's list).
//! - **Short.** The title is cut at 44 characters and the detail is one line of 60.
//! - **Bottom right, above the status bar.** The host sits at the window's bottom right, narrower
//!   than Prism's 360 px, above the status bar. When the bottom dock is too short for three cards
//!   and its toolbar (under [`DOCK_CLEAR`]), the host sits above the dock instead, so a card never
//!   covers a dock's controls. Prism places the host from `ToastAnchor` and only when that
//!   changes; this system sets the host's own node, so the two never fight.
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_prism::inspector::widgets::kit::toast::{Severity, ShowToast, Toasts, dismiss_key};

/// The key information and success toasts share: the newest replaces the one that shows.
pub const ROUTINE: &str = "studio.routine";
/// The key warnings share.
pub const WARNING: &str = "studio.warning";

const TITLE_MAX: usize = 44;
const DETAIL_MAX: usize = 60;
/// The host's width: Prism's is 360.
const WIDTH: f32 = 320.0;
const MARGIN: f32 = 12.0;
/// The status bar's height, and the gap above it.
const STATUS: f32 = 36.0;
const GAP: f32 = 8.0;
/// A bottom dock shorter than this (logical px) is not tall enough for the cards over its content
/// without reaching its toolbar: the host goes above it.
pub const DOCK_CLEAR: f32 = 250.0;

/// `s` as one line of at most `max` characters, ending in `…` when it was cut.
pub fn one_line(s: &str, max: usize) -> String {
    let line = s.lines().next().unwrap_or("").trim();
    if line.chars().count() <= max {
        return line.to_string();
    }
    let mut out: String = line.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// What the Studio asks Prism to show for `t`.
pub fn tidy(mut t: ShowToast) -> ShowToast {
    t.title = one_line(&t.title, TITLE_MAX);
    t.detail = one_line(&t.detail, DETAIL_MAX);
    if t.key.is_none() && !t.progress {
        t.key = match t.severity {
            Severity::Info | Severity::Success => Some(ROUTINE.to_string()),
            Severity::Warning => Some(WARNING.to_string()),
            Severity::Error => None,
        };
    }
    t
}

/// Shows a toast: a routine one takes the place of the one on screen.
pub fn show(world: &mut World, t: ShowToast) {
    let t = tidy(t);
    if let Some(key) = t.key.clone()
        && (key == ROUTINE || key == WARNING)
    {
        dismiss_key(world, &key);
    }
    world.trigger(t);
}

/// Where the host's bottom edge sits, logical px from the window's bottom: above the status bar,
/// or above the bottom dock when that is shorter than [`DOCK_CLEAR`].
pub fn host_bottom(bottom_dock_height: Option<f32>) -> f32 {
    let base = STATUS + GAP;
    match bottom_dock_height {
        Some(h) if h > 0.0 && h < DOCK_CLEAR => base + h,
        _ => base,
    }
}

/// Keeps the toast host at the bottom right while toasts show.
pub fn place_host(
    toasts: Res<Toasts>,
    windows: Query<&Window, With<PrimaryWindow>>,
    docks: Query<(&crate::dock::DockSlot, &ComputedNode)>,
    mut hosts: Query<(&Name, &mut Node), With<GlobalZIndex>>,
) {
    if toasts.visible().is_empty() {
        return;
    }
    let Ok(window) = windows.single() else { return };
    let dock_h = docks
        .iter()
        .find(|(s, _)| s.0 == prism_studio_core::dock::Dock::Bottom)
        .map(|(_, n)| n.size().y * n.inverse_scale_factor());
    let width = WIDTH.min((window.width() - 2.0 * MARGIN).max(160.0));
    let bottom = host_bottom(dock_h);
    for (name, mut node) in &mut hosts {
        if name.as_str() != "toast host" {
            continue;
        }
        let want = (Val::Auto, Val::Px(MARGIN), Val::Px(bottom), Val::Px(width));
        if (node.left, node.right, node.bottom, node.width) != want {
            (node.left, node.right, node.bottom, node.width) = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_clears_a_short_bottom_dock() {
        // a tall dock or none: above the status bar
        assert_eq!(host_bottom(None), 44.0);
        assert_eq!(host_bottom(Some(400.0)), 44.0);
        // a short one: above it
        assert_eq!(host_bottom(Some(120.0)), 164.0);
    }

    #[test]
    fn one_line_cuts_and_marks_the_cut() {
        assert_eq!(one_line("short", 10), "short");
        assert_eq!(one_line("first\nsecond", 20), "first");
        let cut = one_line(
            "1 override moved into assets/prefabs/crystal_pedestal.prefab.ron",
            30,
        );
        assert_eq!(cut.chars().count(), 30);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn routine_news_shares_a_key_and_errors_keep_theirs() {
        let ok = tidy(ShowToast::success("Saved", "assets/a.mat.ron"));
        let info = tidy(ShowToast::info("Reload", "x"));
        let warn = tidy(ShowToast::warning("Careful", "x"));
        let err = tidy(ShowToast::error("Broke", "x"));
        assert_eq!(ok.key.as_deref(), Some(ROUTINE));
        assert_eq!(info.key.as_deref(), Some(ROUTINE));
        assert_eq!(warn.key.as_deref(), Some(WARNING));
        assert_eq!(err.key, None, "an error is counted by Prism, not replaced");
        let mut keyed = ShowToast::success("Saved", "x");
        keyed.key = Some("mine".into());
        assert_eq!(tidy(keyed).key.as_deref(), Some("mine"));
    }
}
