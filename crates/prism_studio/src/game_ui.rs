//! The Game tab (SH3): the project's window onto the running game (§5.5, §9.6). Until the embedded
//! picture of S13 it is a **card** that says what the game is doing, with Play / Stop / Restart,
//! and the input mode: while the game runs, a click on the view *captures* input and `Esc`
//! releases it (the chip says which). Nothing is forwarded to the game yet.

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use prism_studio_core::play::PlayState;

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::play_ui;
use crate::ui;

/// The title and the line under it, from the play state.
pub fn card_text(state: &PlayState, fps: Option<f32>) -> (String, String) {
    let t = |a: &str, b: &str| (a.to_string(), b.to_string());
    match state {
        PlayState::Idle => t("Game is not running", "Press Play to build it and run it."),
        PlayState::Building => t("Building\u{2026}", "The game starts when the build ends."),
        PlayState::BuildFailed {
            cancelled: true, ..
        } => t("Build cancelled", "Nothing was started."),
        PlayState::BuildFailed { errors, .. } => (
            "Build failed".into(),
            format!(
                "{errors} error{}: Build output has them.",
                if *errors == 1 { "" } else { "s" }
            ),
        ),
        PlayState::Starting => t("Starting\u{2026}", "Waiting for the game to connect."),
        PlayState::Running { linked } => (
            "Running in its own window".into(),
            match (linked, fps) {
                (true, Some(f)) => format!("{f:.0} fps \u{b7} the picture embeds here in S13"),
                (true, None) => "Connected \u{b7} the picture embeds here in S13".into(),
                (false, _) => "No Studio link in this build: no frames, no stats.".into(),
            },
        ),
        PlayState::Stopping => t("Stopping\u{2026}", "Ending the game."),
        PlayState::Stopped { .. } => t("Game stopped", "Press Play to run it again."),
        PlayState::Crashed { summary, .. } => ("Game ended with a fault".into(), summary.clone()),
    }
}

/// The input chip's text.
pub fn input_text(running: bool, captured: bool) -> &'static str {
    match (running, captured) {
        (false, _) => "Input: no game",
        (true, false) => "Input: click the view to capture",
        (true, true) => "Input captured \u{b7} Esc releases",
    }
}

/// The Game tab's view, built into `parent` (the document region).
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let state = s.play().state();
    let running = state.has_process();
    let captured = running && studio.view.game_capture;
    let fps = s.play().profile().map(|p| p.fps);
    let (title, line) = card_text(state, fps);
    // The whole view is the capture target while a game runs.
    let stage = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(Val::Px(2.0)),
                ..default()
            },
            BackgroundColor(Color::srgb(0.1, 0.11, 0.13)),
            BorderColor::all(if captured {
                theme.color(token::ACCENT_TOOLS)
            } else {
                Color::NONE
            }),
            ui::tid("studio.game"),
            ChildOf(parent),
        ))
        .id();
    if running && !captured {
        let bg = Color::srgb(0.1, 0.11, 0.13);
        c.entity(stage).insert(ui::Clickable {
            command: StudioCommand::GameCapture(true),
            rest: bg,
            hover: bg,
        });
    }
    let card = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(10.0),
                max_width: Val::Px(420.0),
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
            ui::tid("studio.game.card"),
            ChildOf(stage),
        ))
        .id();
    let (glyph, tone) = play_ui::chip_look(state);
    ui::icon(c, theme, card, glyph, 28.0, tone);
    ui::label(
        c,
        theme,
        card,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        title,
    );
    ui::label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        line,
    );
    let row = c
        .spawn((
            Node {
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    play_ui::play_buttons(c, theme, row, state, "studio.game");
    // The input mode chip (the real modes come with S13).
    ui::chip(
        c,
        theme,
        card,
        if captured { Icon::Lock } else { Icon::Pointer },
        input_text(running, captured),
        if captured {
            token::ACCENT_TOOLS
        } else {
            token::TEXT_TERTIARY
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_says_what_the_game_does() {
        assert_eq!(card_text(&PlayState::Idle, None).0, "Game is not running");
        let (t, l) = card_text(&PlayState::Running { linked: true }, Some(59.6));
        assert_eq!(t, "Running in its own window");
        assert!(l.starts_with("60 fps"));
        let (t, l) = card_text(
            &PlayState::BuildFailed {
                cancelled: false,
                errors: 1,
            },
            None,
        );
        assert_eq!(t, "Build failed");
        assert!(l.starts_with("1 error:"));
        assert_eq!(input_text(true, true), "Input captured \u{b7} Esc releases");
        assert_eq!(input_text(false, true), "Input: no game");
    }
}
