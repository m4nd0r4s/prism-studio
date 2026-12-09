//! The budgets of proposal §4.6 for a project of 5,000 assets, measured in the real window
//! (`PRISM_STUDIO_BUDGET=1`, a release build): how long the project takes to open, how long the
//! Assets page takes to show, what a search keystroke costs, and what a frame costs while the
//! content scrolls through all 5,000 assets, in the grid and in the list. It prints
//! `PRISM_STUDIO_BUDGET …` lines and exits. `PRISM_STUDIO_BUDGET_ASSETS` changes the size.
//!
//! The frame time of a window is bound by the display (60 Hz is 16.7 ms), so the numbers that
//! matter are the second set: the milliseconds the Studio's own page system takes in that frame
//! (`assets_ui::sync`: the model, the regions, the pool of cells).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::winit::WinitSettings;
use bevy_prism::inspector::{InspectorUi, InspectorUiCommand};

use crate::Options;
use crate::assets_ui::probe;
use crate::browser::{AssetCmd, Mode};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::pages;

/// The budget run.
pub struct Budget {
    root: PathBuf,
    assets: usize,
}

impl Budget {
    /// `Some` when `PRISM_STUDIO_BUDGET` is set: generates the project in a temporary directory.
    pub fn from_env(options: &mut Options) -> Option<Budget> {
        std::env::var_os("PRISM_STUDIO_BUDGET")?;
        let assets = std::env::var("PRISM_STUDIO_BUDGET_ASSETS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(5000);
        let tmp = std::env::temp_dir().join(format!("prism_studio_budget_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let root = tmp.join("big");
        let t = Instant::now();
        let made = prism_studio_core::bench::generate_project(&root, assets).expect("a project");
        println!(
            "PRISM_STUDIO_BUDGET generated {} assets in {} folders, {} references, in {:.0} ms",
            made.assets,
            made.dirs,
            made.references,
            t.elapsed().as_secs_f64() * 1000.0
        );
        let config = tmp.join("config");
        let _ = std::fs::create_dir_all(&config);
        options.config_dir = Some(config.clone());
        options.project = None;
        // SAFETY: called first thing in `main`, before Bevy starts any thread.
        unsafe {
            std::env::set_var(
                bevy_prism::inspector::theme::PREFS_ENV,
                config.join("ui.ron"),
            );
        }
        Some(Budget { root, assets })
    }

    /// Adds the run to the app.
    pub fn install(self, app: &mut App) {
        app.insert_resource(WinitSettings::game())
            .insert_resource(Run {
                root: self.root,
                assets: self.assets,
                phase: Phase::Hub,
                t0: Instant::now(),
                frame: 0,
                frames: Vec::new(),
                sync: Vec::new(),
                last_frame: Instant::now(),
                scroll_max: 0.0,
            })
            .add_systems(Last, step);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Hub,
    Opening,
    Showing,
    Settle(u32),
    Search,
    Scroll(Mode),
    Done,
}

#[derive(Resource)]
struct Run {
    root: PathBuf,
    assets: usize,
    phase: Phase,
    t0: Instant,
    frame: u32,
    frames: Vec<f32>,
    sync: Vec<f32>,
    last_frame: Instant,
    scroll_max: f32,
}

fn stats(v: &mut [f32]) -> (f32, f32, f32) {
    if v.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let avg = v.iter().sum::<f32>() / v.len() as f32;
    (
        avg,
        v[(v.len() as f32 * 0.95) as usize % v.len()],
        v[v.len() - 1],
    )
}

fn say(s: String) {
    println!("PRISM_STUDIO_BUDGET {s}");
}

fn step(world: &mut World) {
    let Some(mut run) = world.remove_resource::<Run>() else {
        return;
    };
    let now = Instant::now();
    let dt = now.duration_since(run.last_frame).as_secs_f32() * 1000.0;
    run.last_frame = now;
    run.frame += 1;
    match run.phase {
        Phase::Hub => {
            if run.frame > 10 && !world.resource::<Studio>().is_open() {
                run.t0 = Instant::now();
                world.write_message(StudioCommand::OpenProject(run.root.clone()));
                run.phase = Phase::Opening;
            }
        }
        Phase::Opening => {
            let s = world.resource::<Studio>();
            if let Some(sess) = s.session()
                && sess.library_status() == prism_studio_core::session::LibraryStatus::Ready
            {
                say(format!(
                    "open_to_library_ms={:.0}   (the scan and the index run on a background thread; the window stays live)",
                    run.t0.elapsed().as_secs_f64() * 1000.0
                ));
                let load = sess.with_library(|l| l.load_time).unwrap_or_default();
                say(format!(
                    "library_load_ms={:.0}   (scan + index of {} assets)",
                    load.as_secs_f64() * 1000.0,
                    run.assets
                ));
                run.t0 = Instant::now();
                world.write_message(InspectorUiCommand::Show(pages::ASSETS));
                run.phase = Phase::Showing;
            }
        }
        Phase::Showing => {
            let (shown, pool) = probe::content_cells(world);
            if shown > 0 {
                say(format!(
                    "show_page_ms={:.0}   (Show command to the first filled cell; {shown} cells shown, pool {pool})",
                    run.t0.elapsed().as_secs_f64() * 1000.0
                ));
                say(format!(
                    "page_entities={}   (every UI entity of the page, for {} assets)",
                    probe::page_entities(world),
                    run.assets
                ));
                run.phase = Phase::Settle(30);
            }
        }
        Phase::Settle(n) => {
            if n == 0 {
                // everything on: a flat result of every asset
                for k in ["Material", "Texture", "Vfx", "Script", "Data"] {
                    world.write_message(StudioCommand::Assets(AssetCmd::ToggleKind(k.into())));
                }
                run.phase = Phase::Search;
                run.frame = 0;
            } else {
                run.phase = Phase::Settle(n - 1);
            }
        }
        Phase::Search => {
            // the keystrokes: each rebuilds the rows with the fuzzy ranking
            let queries = ["g", "g1", "g12", "g12 t", "g12 tex", "g12 tex 4"];
            let i = (run.frame / 6) as usize;
            if run.frame % 6 == 1
                && let Some(q) = queries.get(i)
            {
                world.write_message(StudioCommand::Assets(AssetCmd::Search((*q).into())));
            }
            if run.frame % 6 == 4 && i < queries.len() {
                let (rows, took) = {
                    let b = &world.resource::<Studio>().browser;
                    (b.rows.len(), b.last_refresh)
                };
                say(format!(
                    "search \"{}\": {rows} rows, rows rebuilt in {:.2} ms",
                    queries[i],
                    took.as_secs_f64() * 1000.0
                ));
            }
            if i >= queries.len() {
                world.write_message(StudioCommand::Assets(AssetCmd::Search(String::new())));
                run.phase = Phase::Scroll(Mode::Grid);
                run.frame = 0;
                run.frames.clear();
                run.sync.clear();
            }
        }
        Phase::Scroll(mode) => {
            if run.frame == 1 {
                world.write_message(StudioCommand::Assets(AssetCmd::SetMode(mode)));
            }
            let scroll = probe::content_scroll(world);
            if let Some(scroll) = scroll {
                // the spacer is as tall as every row: scroll through all of it
                if run.frame == 20 {
                    let total = world
                        .get::<bevy::ui::ComputedNode>(scroll)
                        .map(|n| n.content_size().y * n.inverse_scale_factor())
                        .unwrap_or(0.0);
                    run.scroll_max = total.max(1.0);
                }
                if run.frame > 20 {
                    // all of the content in 600 frames, ending at the bottom
                    let f = (run.frame - 20) as f32;
                    let y = (f / 600.0 * run.scroll_max).min(run.scroll_max);
                    if let Some(mut p) = world.get_mut::<bevy::ui::ScrollPosition>(scroll) {
                        p.0.y = y;
                    }
                    run.frames.push(dt);
                    run.sync.push(crate::assets_ui::last_sync_ms());
                }
            }
            if run.frame > 20 + 600 {
                let (shown, pool) = probe::content_cells(world);
                let rows = world.resource::<Studio>().browser.rows.len();
                let (fa, fp, fm) = stats(&mut run.frames);
                let (sa, sp, sm) = stats(&mut run.sync);
                say(format!(
                    "scroll {mode:?}: {rows} rows ({:.0} px of content), {} frames; frame ms avg {fa:.1} p95 {fp:.1} max {fm:.1} (display-bound); page system ms avg {sa:.3} p95 {sp:.3} max {sm:.3}; {shown} cells shown of a pool of {pool}",
                    run.scroll_max,
                    run.frames.len(),
                ));
                run.frames.clear();
                run.sync.clear();
                run.frame = 0;
                run.phase = if mode == Mode::Grid {
                    Phase::Scroll(Mode::List)
                } else {
                    Phase::Done
                };
            }
        }
        Phase::Done => {
            if let Some(s) = world.resource_mut::<Studio>().session.as_mut() {
                let (decoded, cached) = s.thumbs().counts();
                say(format!(
                    "thumbnails: {decoded} decoded from their source, {cached} from the cache, while scrolling every texture past"
                ));
            }
            say(format!("rss_mib={:.0}", crate::stats::rss_mib()));
            let _ = world.resource::<InspectorUi>();
            let _ = std::fs::remove_dir_all(run.root.parent().unwrap_or(&run.root));
            world.write_message(AppExit::Success);
            let _ = Duration::ZERO;
            return;
        }
    }
    world.insert_resource(run);
}
