//! `prism-studio [project]`: the Studio. With no argument it shows the hub.
//!
//! Environment: `PRISM_STUDIO_CHECK=1` runs the scripted check and exits (see `docs/studio.md`),
//! `PRISM_STUDIO_BUDGET=1` measures a project of 5,000 assets (release build),
//! `PRISM_STUDIO_STATS=1` prints start-up, idle-frame and memory numbers and exits,
//! `PRISM_STUDIO_CONFIG_DIR` moves the per-user directory.

use bevy::prelude::*;
use prism_studio::{Options, app, budget, check, stats};

fn main() -> AppExit {
    let started = std::time::Instant::now();
    // An app opened from the Finder does not have the folder of `cargo` in its PATH.
    if let Some(path) = prism_studio_core::installed::path_with_tools(
        std::env::var_os("PATH"),
        std::env::home_dir().as_deref(),
    ) {
        // SAFETY: nothing else is running yet: this is the first thing `main` does.
        unsafe { std::env::set_var("PATH", path) };
    }
    let mut options = Options::from_env();
    // The scripted check points everything at a temporary directory before anything else.
    let check = check::Check::from_env(&mut options);
    let budget = budget::Budget::from_env(&mut options);
    // The shell keeps its layout in a file (the zone's width, the last page): the Studio's is
    // per user, beside the recents, unless the environment says otherwise.
    if std::env::var_os(bevy_prism::inspector::theme::PREFS_ENV).is_none()
        && let Some(dir) = &options.config_dir
    {
        let _ = std::fs::create_dir_all(dir);
        // SAFETY: nothing else is running yet: this is the first thing `main` does, before Bevy
        // starts any thread.
        unsafe { std::env::set_var(bevy_prism::inspector::theme::PREFS_ENV, dir.join("ui.ron")) };
    }
    // A downloaded Studio brings the packages of its Marketplace.
    if check.is_none()
        && let (Some(resources), Some(home)) = (
            prism_studio_core::installed::resources(),
            prism_studio_core::pkg::registry::home_dir(),
        )
        && let Err(e) = prism_studio_core::installed::seed_registry(
            &resources.join("packages"),
            &home,
            env!("CARGO_PKG_VERSION"),
        )
    {
        eprintln!("the packages of the Marketplace: {e}");
    }
    let (check_is_none, budget_is_none) = (check.is_none(), budget.is_none());
    let mut app = app(options);
    if let Some(check) = check {
        check.install(&mut app);
    }
    if let Some(budget) = budget {
        budget.install(&mut app);
    }
    // The native menu bar belongs to a real session, not to the scripted runs.
    if check_is_none && budget_is_none && std::env::var_os("PRISM_STUDIO_STATS").is_none() {
        app.add_plugins(prism_studio::menu::NativeMenuPlugin);
    }
    stats::install(&mut app, started);
    app.run()
}
