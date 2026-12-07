//! Spike (a): the v0.8 shell as a standalone application, with no game.
//!
//! `cargo run -p spike_a_shell --release` opens a window that holds nothing but the shell
//! (the Prism inspector's window chrome: header, six grouped tabs, drawer, status bar), maximised.
//! `STUDIO_MODE=zone` keeps the zone at its normal width on the right and puts a plain UI node
//! where a viewport will go (the Studio layout).
use bevy::prelude::*;
use bevy::ui::IsDefaultUiCamera;
use bevy::window::{WindowPosition, WindowResolution};
use bevy_prism::inspector::shell::ShellLayout;
use bevy_prism::inspector::{InspectorUi, InspectorUiCommand, Panel};
use bevy_prism::prelude::*;
use spike_common::SpikeRunPlugin;

fn main() -> AppExit {
    // The shell persists its prefs to `.prism/ui.ron` beside the working directory.
    let mode = std::env::var("STUDIO_MODE").unwrap_or_else(|_| "max".into());
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Prism Studio spike a: the shell, no game".into(),
                    resolution: WindowResolution::new(1400, 860).with_scale_factor_override(1.0),
                    position: WindowPosition::At(IVec2::new(60, 60)),
                    ..default()
                }),
                ..default()
            }),
            PrismPlugins,
            SpikeRunPlugin,
        ))
        .insert_resource(Mode(mode))
        .add_systems(Startup, setup)
        .add_systems(Update, open_shell)
        .run()
}

#[derive(Resource)]
struct Mode(String);

fn setup(mut commands: Commands, mode: Res<Mode>) {
    // The one camera: it draws only UI (no scene exists).
    commands.spawn((Camera2d, IsDefaultUiCamera));
    if mode.0 == "zone" {
        // Stand-in for the viewport panel, left of the shell's zone (520 px wide by default).
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(24.0),
                right: Val::Px(520.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.08, 0.09, 0.11)),
            children![(Text::new("viewport goes here"), TextColor(Color::srgb(0.5, 0.55, 0.6)))],
        ));
    }
}

fn open_shell(
    mut done: Local<bool>,
    mode: Res<Mode>,
    ui: Res<InspectorUi>,
    mut layout: ResMut<ShellLayout>,
    mut cmds: MessageWriter<InspectorUiCommand>,
) {
    if *done {
        return;
    }
    *done = true;
    layout.maximized = mode.0 != "zone";
    if !ui.open {
        cmds.write(InspectorUiCommand::Open(true));
    }
    cmds.write(InspectorUiCommand::Show(Panel::Materials));
}
