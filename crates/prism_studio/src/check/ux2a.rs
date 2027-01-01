//! The pictures of **UX2a** (one visual system, Properties, Hierarchy, toasts, top bar, Assets), on a
//! copy of Volley. Nothing is asserted beyond "the screen is there": the pictures are looked at by a
//! person, before and after the change, at 1728 and at 864 wide.
//!
//! `PRISM_STUDIO_CHECK_ONLY=ux2a PRISM_STUDIO_SHOTS=<dir>` runs it (a Volley built with
//! `--features studio` is needed for the running entity).

use std::fs;
use std::path::{Path, PathBuf};

use bevy_prism::inspector::widgets::kit::toast::ShowToast;
use prism_studio_core::embed::EmbedStatus;
use prism_studio_core::play::PlayState;

use super::layout2::{cmd, settle};
use super::vpbar::resize;
use super::*;
use crate::dock::DockCmd;
use crate::game_view::GameView;
use crate::play_ui::LiveCmd;
use crate::scene_model::SceneCmd;

const LEVEL: &str = "assets/demo/gallery.scene.ron";

fn snap(p: &mut Prog, shots: &Option<PathBuf>, what: &str, tag: &str) {
    let name: &'static str = Box::leak(format!("{what}_{tag}").into_boxed_str());
    p.shot(shots, name);
}

fn select(p: &mut Prog, id: &'static str) {
    p.act(3, &format!("ux2a: select {id}"), move |w, _| {
        cmd(w, DockCmd::Open("studio.properties".into()));
        w.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: id.into(),
            extend: false,
            range: false,
        }));
    });
    settle(p, 30);
}

/// The editing screens at the window's current width.
fn edit_screens(p: &mut Prog, shots: &Option<PathBuf>, tag: &'static str) {
    for (id, what) in [
        ("camera", "properties_camera"),
        ("backdrop", "properties_mesh"),
        ("ship", "properties_instance"),
        ("gem_cyan", "properties_override"),
        ("director", "properties_script"),
    ] {
        select(p, id);
        snap(p, shots, what, tag);
    }
    p.act(3, "ux2a: the Hierarchy", |w, _| {
        cmd(w, DockCmd::Open("studio.hierarchy".into()));
    });
    settle(p, 30);
    snap(p, shots, "hierarchy", tag);
    p.act(3, "ux2a: Assets", |w, _| {
        cmd(w, DockCmd::Open("studio.assets".into()));
    });
    settle(p, 30);
    snap(p, shots, "assets", tag);
    p.act(3, "ux2a: toasts", |w, _| {
        crate::toasts::show(
            w,
            ShowToast::success("Saved", "assets/demo/gallery.scene.ron"),
        );
        for i in 0..4 {
            crate::toasts::show(
                w,
                ShowToast::error(format!("Error {i}"), "something failed in a script"),
            );
        }
    });
    settle(p, 30);
    snap(p, shots, "toasts", tag);
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    p.act(0, "close the fixture project", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
    let tmp = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(root.to_path_buf());
    super::i3::open_volley(p, &tmp);
    resize(p, "ux2a", 1728.0, 985.0, false);
    p.act(6, "ux2a: the default layout, the gallery scene", |w, _| {
        cmd(w, DockCmd::Reset);
        w.write_message(StudioCommand::OpenDocument {
            rel: LEVEL.into(),
            line: None,
        });
    });
    p.until("ux2a: the scene is on screen", 120, |w| {
        studio(w).scene.current.as_deref() == Some(LEVEL)
            && studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| s.get("ship").is_some())
    });
    settle(p, 60);
    edit_screens(p, shots, "1728");
    resize(p, "ux2a", 864.0, 985.0, false);
    settle(p, 60);
    edit_screens(p, shots, "864");
    resize(p, "ux2a", 1728.0, 985.0, false);
    settle(p, 40);

    // the running game
    let Some(exe) = super::s13::exe() else {
        return;
    };
    p.act(2, "ux2a: a game to play", move |w, _| {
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
    p.act(3, "ux2a: the Game tab", |w, _| {
        w.write_message(StudioCommand::ShowGame);
    });
    settle(p, 40);
    p.act(3, "ux2a: Play", |w, _| {
        w.write_message(StudioCommand::PlayLastGood);
    });
    p.until("ux2a: the game streams", 120, |w| {
        super::s13::status(w) == EmbedStatus::Streaming && w.resource::<GameView>().showing()
    });
    p.until("ux2a: the picture is lit", 60, |w| {
        w.resource::<GameView>().lit > 0.05
    });
    settle(p, 120);
    for tag in ["1728", "864"] {
        if tag == "864" {
            resize(p, "ux2a", 864.0, 985.0, false);
            settle(p, 60);
        }
        p.act(4, "ux2a: select a running entity", |w, _| {
            cmd(w, DockCmd::Open("studio.properties".into()));
            let id = studio(w)
                .play_view
                .live_rows
                .iter()
                .find(|r| r.name.contains("Enemy"))
                .or_else(|| studio(w).play_view.live_rows.first())
                .map(|r| r.id);
            w.write_message(StudioCommand::Live(LiveCmd::Select(id)));
        });
        settle(p, 60);
        snap(p, shots, "properties_live", tag);
        p.act(4, "ux2a: the running Hierarchy", |w, _| {
            cmd(w, DockCmd::Open("studio.hierarchy".into()));
        });
        settle(p, 30);
        snap(p, shots, "hierarchy_live", tag);
    }
    p.act(3, "ux2a: Stop", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.until("ux2a: the game has stopped", 60, |w| {
        studio(w).session().is_some_and(|s| {
            !matches!(
                s.play().state(),
                PlayState::Running { .. } | PlayState::Stopping | PlayState::Starting
            )
        })
    });
}
