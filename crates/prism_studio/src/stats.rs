//! Measurements for the budgets of proposal §4.6: time to the window and to the shell, frames
//! drawn while nothing changes, resident memory.
//!
//! `PRISM_STUDIO_STATS=1 prism-studio [project]` prints `STUDIO_STATS` lines and exits:
//!
//! ```text
//! STUDIO_STATS first_frame_ms=…        process start to the first frame
//! STUDIO_STATS ready_ms=…              process start to the hub (or the shell, with a project)
//! STUDIO_STATS idle_frames=… idle_secs=5   frames drawn in the window after it settled
//! STUDIO_STATS rss_mib=…
//! ```
//!
//! `PRISM_STUDIO_STATS_SECS` sets the idle window (default 5); the idle count starts
//! `PRISM_STUDIO_STATS_SETTLE` seconds (default 1) after the Studio is ready, so the start-up frames and the shell's skeletons are not counted.

use std::time::{Duration, Instant};

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy_prism::inspector::InspectorUi;

use crate::model::Studio;
use crate::pages;

#[derive(Resource)]
struct Stats {
    started: Instant,
    first_frame: Option<Duration>,
    ready: Option<(Instant, Duration)>,
    window_start: Option<(Instant, u32)>,
    secs: f32,
    settle: f32,
    printed_exit: bool,
}

/// Installs the measurements if `PRISM_STUDIO_STATS` is set.
pub fn install(app: &mut App, started: Instant) {
    if std::env::var_os("PRISM_STUDIO_STATS").is_none() {
        return;
    }
    let secs = std::env::var("PRISM_STUDIO_STATS_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5.0);
    app.insert_resource(Stats {
        started,
        first_frame: None,
        ready: None,
        window_start: None,
        secs,
        settle: std::env::var("PRISM_STUDIO_STATS_SETTLE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1.0),
        printed_exit: false,
    })
    .add_systems(Last, measure);
}

pub(crate) fn rss_mib() -> f64 {
    let pid = std::process::id().to_string();
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map_or(0.0, |kib| kib / 1024.0)
}

fn measure(
    mut stats: ResMut<Stats>,
    frames: Res<FrameCount>,
    studio: Res<Studio>,
    ui: Res<InspectorUi>,
    dock: Res<crate::dock::DockState>,
    mut exit: MessageWriter<AppExit>,
) {
    if stats.first_frame.is_none() {
        stats.first_frame = Some(stats.started.elapsed());
        println!(
            "STUDIO_STATS first_frame_ms={:.0}",
            stats.started.elapsed().as_secs_f64() * 1000.0
        );
    }
    // Ready: the hub is built, or the project's shell page is.
    let ready = if studio.is_open() {
        ui.open
            && dock
                .body(pages::ASSETS.id())
                .is_some_and(|_| dock.shown(pages::ASSETS.id()))
            && studio.revs.bar > 0
    } else {
        studio.revs.hub > 0 && frames.0 > 2 && !ui.open
    };
    if ready && stats.ready.is_none() {
        let d = stats.started.elapsed();
        stats.ready = Some((Instant::now(), d));
        println!(
            "STUDIO_STATS ready_ms={:.0} frame={}",
            d.as_secs_f64() * 1000.0,
            frames.0
        );
    }
    let Some((at, _)) = stats.ready else { return };
    if stats.window_start.is_none() && at.elapsed().as_secs_f32() >= stats.settle {
        stats.window_start = Some((Instant::now(), frames.0));
    }
    if let Some((t0, f0)) = stats.window_start
        && t0.elapsed().as_secs_f32() >= stats.secs
        && !stats.printed_exit
    {
        stats.printed_exit = true;
        println!(
            "STUDIO_STATS idle_frames={} idle_secs={}",
            frames.0 - f0,
            stats.secs
        );
        println!("STUDIO_STATS rss_mib={:.0}", rss_mib());
        exit.write(AppExit::Success);
    }
}
