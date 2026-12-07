//! Shared spike plumbing: auto-exit and screenshots, driven by environment variables so no
//! window outlives its run.
//!
//! * `STUDIO_EXIT_AFTER=<frames>`: exit after that many frames (default: never).
//! * `STUDIO_SHOT=<path.png>`: take a screenshot of the primary window one frame before exiting
//!   (`STUDIO_SHOT_AT=<frame>` overrides the frame).
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

/// Auto-exit and screenshot plugin.
pub struct SpikeRunPlugin;

#[derive(Resource, Default)]
struct Run {
    frame: u32,
    exit_after: Option<u32>,
    shot: Option<String>,
    shot_at: Option<u32>,
}

impl Plugin for SpikeRunPlugin {
    fn build(&self, app: &mut App) {
        let env = |k: &str| std::env::var(k).ok();
        let exit_after = env("STUDIO_EXIT_AFTER").and_then(|s| s.parse().ok());
        let shot = env("STUDIO_SHOT");
        let shot_at = env("STUDIO_SHOT_AT")
            .and_then(|s| s.parse().ok())
            .or(exit_after.map(|n: u32| n.saturating_sub(5)));
        app.insert_resource(Run { frame: 0, exit_after, shot, shot_at })
            .add_systems(Last, tick);
    }
}

fn tick(mut run: ResMut<Run>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    run.frame += 1;
    if let (Some(path), Some(at)) = (run.shot.clone(), run.shot_at)
        && run.frame == at
    {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
    if let Some(n) = run.exit_after
        && run.frame >= n
    {
        exit.write(AppExit::Success);
    }
}
