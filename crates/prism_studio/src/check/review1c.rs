//! The pictures of the **UX1c screen review**: the screens the first review (2026-12-15) did not
//! see, on a copy of Volley that is really playing. Nothing is asserted beyond "the screen is
//! there": the pictures are looked at by a person.
//!
//! Game stopped, Play running, the command palette, the debugger attached to the running game,
//! the Profiler, the REPL and the running world in the Hierarchy, each at 1728 and at 864 wide.
//!
//! `PRISM_STUDIO_CHECK_ONLY=review1c PRISM_STUDIO_SHOTS=<dir>` runs it (needs a Volley built with
//! `--features studio`).

use std::fs;
use std::path::{Path, PathBuf};

use bevy_prism::inspector::shell::palette::PaletteState;
use prism_studio_core::debug::State;
use prism_studio_core::embed::EmbedStatus;
use prism_studio_core::play::PlayState;

use super::layout2::{cmd, settle};
use super::vpbar::resize;
use super::*;
use crate::dock::DockCmd;
use crate::game_view::GameView;
use crate::play_ui::LiveCmd;

/// A picture named `<what>_<tag>` (the names live for the whole run).
fn snap(p: &mut Prog, shots: &Option<PathBuf>, what: &str, tag: &str) {
    let name: &'static str = Box::leak(format!("{what}_{tag}").into_boxed_str());
    p.shot(shots, name);
}

fn open_panel(p: &mut Prog, id: &'static str) {
    p.act(4, &format!("review: open {id}"), move |w, _| {
        cmd(w, DockCmd::Open(id.into()));
    });
    settle(p, 50);
}

/// The running game's screens at the window's current width.
fn screens(p: &mut Prog, shots: &Option<PathBuf>, tag: &'static str) {
    p.act(4, "review: the Game tab", |w, _| {
        w.write_message(StudioCommand::ShowGame);
    });
    settle(p, 40);
    snap(p, shots, "ux1c_play_running", tag);
    // the command palette
    p.keys(&[KeyCode::SuperLeft], KeyCode::KeyK, 4);
    p.until("review: the palette is open", 20, |w| {
        w.resource::<PaletteState>().is_open()
    });
    settle(p, 20);
    snap(p, shots, "ux1c_palette", tag);
    p.keys(&[], KeyCode::Escape, 4);
    settle(p, 10);
    // the debugger, attached
    open_panel(p, "studio.debugger");
    p.act(4, "review: attach the debugger", |w, _| {
        w.write_message(StudioCommand::Debug(crate::debug_ui::DebugCmd::Attach));
    });
    p.until("review: the debugger is attached", 30, |w| {
        studio(w).debug.dbg.state != State::Disconnected
    });
    settle(p, 40);
    snap(p, shots, "ux1c_debugger_attached", tag);
    // the Profiler and the REPL, with the game running
    open_panel(p, "studio.profiler");
    snap(p, shots, "ux1c_profiler_running", tag);
    open_panel(p, "studio.repl");
    snap(p, shots, "ux1c_repl_running", tag);
    // the running world, as the Hierarchy and Properties show it
    open_panel(p, "studio.console");
    p.act(4, "review: select a running entity", |w, _| {
        let id = studio(w)
            .play_view
            .live_rows
            .iter()
            .find(|r| r.name.contains("Enemy"))
            .or_else(|| studio(w).play_view.live_rows.first())
            .map(|r| r.id);
        w.write_message(StudioCommand::Live(LiveCmd::Select(id)));
    });
    settle(p, 40);
    snap(p, shots, "ux1c_live", tag);
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    p.act(0, "close the fixture project", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
    let Some(exe) = super::s13::exe() else {
        p.act(1, "no Volley build with the studio feature", |_, r| {
            r.ok(true, "no Volley binary: the review pictures are skipped");
        });
        return;
    };
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(root.to_path_buf());
    super::i3::open_volley(p, &tmp);
    resize(p, "review", 1728.0, 985.0, false);
    p.act(6, "review: the default layout", |w, _| {
        cmd(w, DockCmd::Reset);
    });
    settle(p, 40);
    // Game, stopped
    p.act(4, "review: the Game tab, stopped", |w, _| {
        w.write_message(StudioCommand::ShowGame);
    });
    settle(p, 60);
    p.shot(shots, "ux1c_game_stopped_1728");
    p.act(2, "review: a game to play", move |w, _| {
        let root = studio(w)
            .session()
            .map(|s| s.project().root().to_path_buf());
        if let Some(root) = root {
            let _ = fs::create_dir_all(root.join(".prism"));
            let _ = fs::write(
                root.join(".prism/last_good_build.json"),
                serde_json::json!({"exe": exe, "linked": true, "at": 1}).to_string(),
            );
        }
        // SAFETY: set before Play starts, on the main thread between frames.
        unsafe { std::env::set_var("VOLLEY_NO_MENU", "1") };
    });
    p.act(3, "review: Play", |w, _| {
        w.write_message(StudioCommand::PlayLastGood);
    });
    p.until("review: the game streams", 120, |w| {
        super::s13::status(w) == EmbedStatus::Streaming && w.resource::<GameView>().showing()
    });
    p.until("review: the picture is lit", 60, |w| {
        w.resource::<GameView>().lit > 0.05
    });
    settle(p, 120);
    screens(p, shots, "1728");

    resize(p, "review", 864.0, 985.0, false);
    settle(p, 60);
    screens(p, shots, "864");

    p.act(3, "review: Stop", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.until("review: the game has stopped", 60, |w| {
        studio(w).session().is_some_and(|s| {
            !matches!(
                s.play().state(),
                PlayState::Running { .. } | PlayState::Stopping | PlayState::Starting
            )
        })
    });
    p.shot(shots, "ux1c_game_stopped_864");
}
