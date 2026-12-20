//! Deterministic video capture. While a cutscene runs with [`CaptureSettings`] present, the game's clock steps by exactly `1 / fps`
//! each frame and every frame is written as `frame_00000.png`, `frame_00001.png`, ... into the folder. How fast the machine renders
//! changes nothing in the pictures. When the cutscene ends, `cues.json` (the sounds and music of the timeline with their times) and
//! `capture.json` are written and the app exits. Turning the frames into a video is `ffmpeg -framerate <fps> -i frame_%05d.png ...`
//! (the `tools/` of the project do it).
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::tasks::AsyncComputeTaskPool;
use bevy::time::TimeUpdateStrategy;

use crate::Cinema;

/// Insert this (before the first frame) to capture the cutscene that runs.
#[derive(Resource, Clone)]
pub struct CaptureSettings {
    pub dir: PathBuf,
    pub fps: u32,
    /// What to take pictures of: an image the camera renders to, or the primary window when there is none.
    pub image: Option<Handle<Image>>,
    /// Frames written without being asked: the picture stops after this many (a guard against a script that never ends).
    pub limit: u32,
}

#[derive(Resource, Default)]
pub struct CaptureState {
    pub frame: u32,
    pending: Arc<AtomicUsize>,
    advance: bool,
    written: bool,
}

/// Frames waiting to be written before the clock waits for them.
const BACKLOG: usize = 10;

pub fn run_condition(settings: Option<Res<CaptureSettings>>) -> bool {
    settings.is_some()
}

/// Takes the picture of the frame that just was made, and decides whether the next one moves the clock.
pub fn capture(mut commands: Commands, settings: Res<CaptureSettings>, mut state: ResMut<CaptureState>, cinema: Res<Cinema>, mut strategy: ResMut<TimeUpdateStrategy>, mut exit: MessageWriter<AppExit>) {
    if cinema.active && state.advance && state.frame < settings.limit {
        let name = settings.dir.join(format!("frame_{:05}.png", state.frame));
        state.frame += 1;
        let pending = state.pending.clone();
        pending.fetch_add(1, Ordering::SeqCst);
        let shot = match &settings.image {
            Some(image) => Screenshot::image(image.clone()),
            None => Screenshot::primary_window(),
        };
        commands.spawn(shot).observe(move |captured: On<ScreenshotCaptured>| {
            let image = captured.image.clone();
            let (name, pending) = (name.clone(), pending.clone());
            AsyncComputeTaskPool::get()
                .spawn(async move {
                    match image.try_into_dynamic() {
                        Ok(picture) => {
                            if let Err(e) = picture.to_rgb8().save(&name) {
                                error!("capture: {}: {e}", name.display());
                            }
                        }
                        Err(e) => error!("capture: {e}"),
                    }
                    pending.fetch_sub(1, Ordering::SeqCst);
                })
                .detach();
        });
    }
    state.advance = false;
    if cinema.active && state.frame >= settings.limit {
        error!("capture: the limit of {} frames is reached and the cutscene is not over (a script that waits for ever?): stopping", settings.limit);
        exit.write(AppExit::error());
        return;
    }
    if cinema.active {
        // the clock waits while the pictures of the past are written, and moves by one frame otherwise
        let waiting = state.pending.load(Ordering::SeqCst) >= BACKLOG;
        state.advance = !waiting;
        *strategy = TimeUpdateStrategy::ManualDuration(if waiting { std::time::Duration::ZERO } else { std::time::Duration::from_secs_f64(1.0 / settings.fps.max(1) as f64) });
    } else {
        *strategy = TimeUpdateStrategy::Automatic;
        if cinema.ended && !state.written && state.pending.load(Ordering::SeqCst) == 0 {
            state.written = true;
            let cues: Vec<serde_json::Value> = cinema.cues.iter().map(|c| serde_json::json!({ "t": c.time, "kind": c.kind, "name": c.name, "volume": c.volume, "pitch": c.pitch })).collect();
            let _ = std::fs::write(settings.dir.join("cues.json"), serde_json::to_string_pretty(&cues).unwrap_or_default());
            let info = serde_json::json!({ "fps": settings.fps, "frames": state.frame, "seconds": state.frame as f32 / settings.fps.max(1) as f32 });
            let _ = std::fs::write(settings.dir.join("capture.json"), info.to_string());
            info!("capture: {} frames in {}", state.frame, settings.dir.display());
            exit.write(AppExit::Success);
        }
    }
}
