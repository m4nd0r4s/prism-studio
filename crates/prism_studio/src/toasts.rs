//! How the Studio shows its toasts (the cards are Prism's: `ShowToast`, three at a time, 360 px).
//!
//! What real use showed (Volley, 2026-12): a save, an undo and a delete in a row stacked three
//! cards over the Details panel at the bottom of the zone, each with a two-line detail.
//!
//! - **One routine card.** Information and success are news, not questions: a new one replaces the
//!   one on screen (they share a key), so they never stack. Warnings replace each other the same way.
//!   Errors keep Prism's rule (they stay until dismissed, and a repeat is counted).
//! - **Short.** The title is cut at 44 characters and the detail is one line of 60.
//! - **Away from Details.** The host sits at the bottom left of the *document area* (above the status
//!   bar and the viewport's hint line), narrower than Prism's 360 px, and never over the zone.
//!   Prism places the host from `ToastAnchor` and only when that changes; this system sets the host's
//!   own node, so the two never fight.
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_prism::inspector::shell::ShellMetrics;
use bevy_prism::inspector::widgets::kit::toast::{Severity, ShowToast, Toasts, dismiss_key};

/// The key information and success toasts share: the newest replaces the one that shows.
pub const ROUTINE: &str = "studio.routine";
/// The key warnings share.
pub const WARNING: &str = "studio.warning";

const TITLE_MAX: usize = 44;
const DETAIL_MAX: usize = 60;
/// The host's width: Prism's is 360.
const WIDTH: f32 = 300.0;
const MARGIN: f32 = 12.0;
/// Above the status bar and the viewport's hint line.
const BOTTOM: f32 = 36.0 + 52.0;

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

/// Keeps the toast host at the bottom left of the document area while toasts show.
pub fn place_host(
    toasts: Res<Toasts>,
    metrics: Res<ShellMetrics>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut hosts: Query<(&Name, &mut Node), With<GlobalZIndex>>,
) {
    if toasts.visible().is_empty() {
        return;
    }
    let Ok(window) = windows.single() else { return };
    // The document area is what is left of the zone; a very narrow one still gets a card, but the
    // card ends where the zone begins.
    let area = (window.width() - metrics.zone_width).max(0.0);
    let width = WIDTH.min((area - 2.0 * MARGIN).max(160.0));
    for (name, mut node) in &mut hosts {
        if name.as_str() != "toast host" {
            continue;
        }
        let want = (Val::Px(MARGIN), Val::Auto, Val::Px(BOTTOM), Val::Px(width));
        if (node.left, node.right, node.bottom, node.width) != want {
            (node.left, node.right, node.bottom, node.width) = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
