//! The Game tab (SH3, S13): the project's window onto the running game (§5.5, §9.6).
//!
//! While the game streams its picture (S13) the view is the **picture**, fitted into the stage,
//! with a toolbar at the top left (resolution, pop-out, the live numbers) and the input chip at the
//! bottom left; a click on the picture captures input and `Esc` releases it
//! ([`crate::game_view::forward`] sends the events). Otherwise (no game, no link, popped out, an
//! older link) it is the **card** that says what the game is doing, with Play / Stop / Restart.

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, Tooltip};
use prism_studio_core::embed::EmbedStatus;
use prism_studio_core::play::PlayState;

use crate::commands::StudioCommand;
use crate::game_view::{GameCmd, GameMenu, GamePicture, GameStage, GameStatsText, stats_line};
use crate::model::Studio;
use crate::play_ui;
use crate::ui;

/// The title and the line under it, from the play state.
pub fn card_text(
    state: &PlayState,
    fps: Option<f32>,
    embed: &EmbedStatus,
    popout: bool,
) -> (String, String) {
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
        PlayState::Running { linked: false } => t(
            "Running in its own window",
            "No Studio link in this build: no frames, no stats.",
        ),
        PlayState::Running { linked: true } => {
            let fps = fps
                .map(|f| format!("{f:.0} fps \u{b7} "))
                .unwrap_or_default();
            match (popout, embed) {
                (true, _) => (
                    "Running in its own window".into(),
                    format!("{fps}Bring it back to see it here."),
                ),
                (_, EmbedStatus::Unsupported) => (
                    "Running in its own window".into(),
                    format!(
                        "{fps}This build's Studio link cannot stream its picture: rebuild it against a current prism_studio_link."
                    ),
                ),
                (_, EmbedStatus::Failed(why)) => {
                    ("The picture cannot be embedded".into(), why.clone())
                }
                _ => t(
                    "Connecting\u{2026}",
                    "Waiting for the game's first picture.",
                ),
            }
        }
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
    let embed = s.play().embed().status();
    let streaming = matches!(state, PlayState::Running { linked: true })
        && !studio.view.game_popout
        && embed == EmbedStatus::Streaming;
    let bg = Color::srgb(0.1, 0.11, 0.13);
    // The stage: the picture, or the card, in a frame that is the accent while input is captured.
    let stage = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(Val::Px(2.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(if captured {
                theme.color(token::ACCENT_TOOLS)
            } else {
                Color::NONE
            }),
            GameStage,
            ui::tid("studio.game"),
            ChildOf(parent),
        ))
        .id();
    if streaming {
        build_picture(c, theme, stage, studio, captured);
    } else {
        build_card(c, theme, stage, studio, captured, &embed);
    }
}

/// The picture, its toolbar and the input chip.
fn build_picture(
    c: &mut Commands,
    theme: &PrismTheme,
    stage: Entity,
    studio: &Studio,
    captured: bool,
) {
    // the picture takes the click that captures; its image and size are the view system's
    let pic = c
        .spawn((
            GamePicture,
            ImageNode::default(),
            Node {
                width: Val::Px(0.0),
                height: Val::Px(0.0),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::NONE),
            Visibility::Hidden,
            ui::tid("studio.game.picture"),
            Name::new("studio.game.picture"),
            ChildOf(stage),
        ))
        .id();
    if !captured {
        c.entity(pic).insert(ui::Clickable {
            command: StudioCommand::GameCapture(true),
            rest: Color::NONE,
            hover: Color::NONE,
        });
    }
    // the toolbar, an overlay at the top left
    let bar = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(10.0),
                top: Val::Px(10.0),
                padding: UiRect::all(Val::Px(3.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.92)),
            ui::tid("studio.game.toolbar"),
            ChildOf(stage),
        ))
        .id();
    let menu = ui::button(
        c,
        theme,
        bar,
        "studio.game.resolution",
        &studio.view.game_preset.label(),
        Some(Icon::ChevronDown),
        None,
        ButtonKind::Ghost,
        StudioCommand::Game(GameCmd::Refresh),
        true,
    );
    c.entity(menu).remove::<ui::StudioButton>().insert((
        GameMenu,
        Tooltip::new("Resolution: the size of the game's window".to_string()),
    ));
    let pop = ui::button(
        c,
        theme,
        bar,
        "studio.game.popout",
        "Pop out",
        Some(Icon::ExternalLink),
        None,
        ButtonKind::Ghost,
        StudioCommand::Game(GameCmd::PopOut(true)),
        true,
    );
    c.entity(pop).insert(Tooltip::new(
        "Show the game in its own window again".to_string(),
    ));
    let (fps, ms, input) = studio
        .session()
        .map(|s| {
            let st = s.play().embed().stats();
            (st.fps, st.frame_mean_ms, st.input_mean_ms)
        })
        .unwrap_or_default();
    let stats = ui::label(
        c,
        theme,
        bar,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        stats_line(fps, ms, input, UVec2::ZERO),
    );
    c.entity(stats).insert((
        GameStatsText,
        Node {
            margin: UiRect::horizontal(Val::Px(6.0)),
            ..default()
        },
        ui::tid("studio.game.stats"),
    ));
    // the input chip, bottom left
    let corner = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(10.0),
                bottom: Val::Px(10.0),
                ..default()
            },
            ui::tid("studio.game.chip"),
            ChildOf(stage),
        ))
        .id();
    input_chip(c, theme, corner, true, captured);
}

fn input_chip(c: &mut Commands, theme: &PrismTheme, parent: Entity, running: bool, captured: bool) {
    ui::chip(
        c,
        theme,
        parent,
        if captured { Icon::Lock } else { Icon::Pointer },
        input_text(running, captured),
        if captured {
            token::ACCENT_TOOLS
        } else {
            token::TEXT_TERTIARY
        },
    );
}

/// The card: what the game is doing, when there is no picture.
fn build_card(
    c: &mut Commands,
    theme: &PrismTheme,
    stage: Entity,
    studio: &Studio,
    captured: bool,
    embed: &EmbedStatus,
) {
    let Some(s) = studio.session() else { return };
    let state = s.play().state();
    let running = state.has_process();
    let fps = s.play().profile().map(|p| p.fps);
    let (title, line) = if s.play().mode() == prism_studio_core::play::PlayMode::Standalone
        && matches!(state, PlayState::Running { .. })
    {
        (
            "Running standalone".to_string(),
            "A release build in its own window, as it ships. Stop closes it; Play (debug) embeds it here."
                .to_string(),
        )
    } else {
        card_text(state, fps, embed, studio.view.game_popout)
    };
    // a game that runs in its own window: a click here is not input for it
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
    let text = ui::label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        line,
    );
    c.entity(text).insert(Node {
        max_width: Val::Px(380.0),
        ..default()
    });
    c.entity(text).insert(TextLayout {
        justify: Justify::Center,
        ..default()
    });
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
    if matches!(state, PlayState::Running { linked: true }) {
        let (label, id, cmd) = if studio.view.game_popout {
            (
                "Bring back",
                "studio.game.bring_back",
                GameCmd::PopOut(false),
            )
        } else {
            ("Pop out", "studio.game.popout", GameCmd::PopOut(true))
        };
        ui::button(
            c,
            theme,
            row,
            id,
            label,
            Some(Icon::ExternalLink),
            None,
            ButtonKind::Ghost,
            StudioCommand::Game(cmd),
            true,
        );
    }
    input_chip(c, theme, card, running, captured && running);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_says_what_the_game_does() {
        let on = EmbedStatus::Streaming;
        assert_eq!(
            card_text(&PlayState::Idle, None, &on, false).0,
            "Game is not running"
        );
        let linked = PlayState::Running { linked: true };
        let (t, l) = card_text(&linked, Some(59.6), &on, true);
        assert_eq!(t, "Running in its own window");
        assert!(l.starts_with("60 fps"));
        assert_eq!(
            card_text(&linked, None, &EmbedStatus::Waiting, false).0,
            "Connecting\u{2026}"
        );
        assert!(
            card_text(&linked, None, &EmbedStatus::Unsupported, false)
                .1
                .contains("cannot stream")
        );
        let (t, l) = card_text(
            &PlayState::BuildFailed {
                cancelled: false,
                errors: 1,
            },
            None,
            &on,
            false,
        );
        assert_eq!(t, "Build failed");
        assert!(l.starts_with("1 error:"));
        assert_eq!(input_text(true, true), "Input captured \u{b7} Esc releases");
        assert_eq!(input_text(false, true), "Input: no game");
    }
}
