//! The scripted check of **the Game tab while no game runs** (UX1c), on a copy of Volley.
//!
//! * Before the tab shows nothing draws: every scene camera is off and the preview's draw counter
//!   stands still.
//! * A real click on the Game tab shows the scene through **its own camera**: Volley's camera is an
//!   orthographic `AutoMin` one with HDR, bloom and ACES, and the picture is read back from the
//!   preview's image (lit, not uniform, the stage's shape); the camera that draws is a scene camera
//!   that sees no editor layer; the **Preview** label is on screen; the picture changes when the
//!   camera moves in the document.
//! * Hidden again (the Scene tab) it costs nothing: the counter stops, every camera is off.
//! * Two cameras: the menu lists them (the main one first), picking one draws it, *Always the main
//!   camera* gives the first back. One camera: its name, no menu.
//! * No camera: the empty state; **Add camera** under a real pointer gives a picture and one Undo
//!   takes it away; undoing the deletion brings the scene's own camera back.
//! * No scene: the empty state offers the main scene and opens it.
//! * The resolution menu is the running game's: a 4:3 resolution is a 4:3 picture inside the stage.
//! * **Play takes the tab over and Stop returns to the preview** (with a Volley built with its
//!   `studio` feature; skipped with a note otherwise).
//!
//! `PRISM_STUDIO_CHECK_ONLY=gamepreview` runs it alone; `PRISM_STUDIO_SHOTS=<dir>` keeps pictures.

use std::path::PathBuf;
use std::sync::Arc;

use bevy::camera::visibility::RenderLayers;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::ui::ComputedNode;
use prism_scene::spawn::SceneEntityId;
use prism_studio_core::embed::EmbedStatus;
use prism_studio_core::play::PlayState;

use super::layout2::{Finder, click, click_id, menu_row, named, settle};
use super::vpbar::resize;
use super::*;
use crate::game_preview::{GamePreview, PreviewCamButton, PreviewMode, PreviewPart, picture_size};
use crate::game_view::{GameCmd, GamePreset, GameView};
use crate::scene_model::{Preset, SceneCmd};
use crate::tabs::StripTab;
use crate::ui::StudioButton;

const ARENA: &str = "assets/levels/arena.scene.ron";

fn prev(w: &World) -> &GamePreview {
    w.resource::<GamePreview>()
}

/// What a read-back of the preview's picture holds.
#[derive(Resource, Default, Clone)]
struct Pixels {
    done: bool,
    /// The share of pixels that are not near black.
    lit: f32,
    /// A hash of the picture, to tell two pictures apart.
    hash: u64,
    /// The mean colour.
    mean: [f32; 3],
    /// The share of pixels that differ from the first pixel (0 = one flat colour).
    varied: f32,
    size: UVec2,
}

#[derive(Resource, Default, Clone)]
struct Kept(Pixels);

fn read_back(w: &mut World) {
    w.insert_resource(Pixels::default());
    let Some(img) = prev(w).image.clone() else {
        return;
    };
    w.commands().spawn(Screenshot::image(img)).observe(
        |e: On<ScreenshotCaptured>, mut out: ResMut<Pixels>| {
            let size = e.image.size();
            let Some(data) = e.image.data.as_ref() else {
                out.done = true;
                return;
            };
            let (mut lit, mut n) = (0usize, 0usize);
            let (mut hash, mut sum) = (0xcbf29ce484222325u64, [0f64; 3]);
            let first = [data[0], data[1], data[2]];
            let mut differs = 0usize;
            for px in data.chunks(4) {
                n += 1;
                if u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]) > 45 {
                    lit += 1;
                }
                if px[0].abs_diff(first[0]) > 6
                    || px[1].abs_diff(first[1]) > 6
                    || px[2].abs_diff(first[2]) > 6
                {
                    differs += 1;
                }
                for (i, c) in px.iter().take(3).enumerate() {
                    sum[i] += f64::from(*c);
                }
                // (every 7th pixel is enough to tell two pictures apart)
                if n % 7 == 0 {
                    for c in &px[..3] {
                        hash = (hash ^ u64::from(*c)).wrapping_mul(0x100000001b3);
                    }
                }
            }
            let n = n.max(1) as f64;
            out.lit = lit as f32 / n as f32;
            out.varied = differs as f32 / n as f32;
            out.mean = [
                (sum[0] / n) as f32,
                (sum[1] / n) as f32,
                (sum[2] / n) as f32,
            ];
            out.hash = hash;
            out.size = size;
            out.done = true;
        },
    );
    w.flush();
}

fn read(w: &World) -> Pixels {
    w.get_resource::<Pixels>().cloned().unwrap_or_default()
}

/// A picture read back and waited for.
fn pixels(p: &mut Prog, what: &'static str) {
    p.act(10, &format!("UX1c: read the picture ({what})"), |w, _| {
        read_back(w);
    });
    p.until(&format!("UX1c: the picture was read ({what})"), 20, |w| {
        read(w).done
    });
}

fn scene_cameras(w: &mut World) -> Vec<(String, bool)> {
    let mut q = w.query::<(&SceneEntityId, &Camera)>();
    let mut v: Vec<(String, bool)> = q.iter(w).map(|(i, c)| (i.0.clone(), c.is_active)).collect();
    v.sort();
    v
}

fn active_scene_cameras(w: &mut World) -> usize {
    scene_cameras(w).iter().filter(|(_, on)| *on).count()
}

fn on_screen(w: &mut World, e: Entity) -> bool {
    w.get::<ComputedNode>(e).is_some_and(|c| c.size.x > 0.0)
        && w.get::<Node>(e).is_some_and(|n| n.display != Display::None)
}

fn tab_game() -> Finder {
    Arc::new(|w| {
        let mut q = w.query::<(Entity, &StripTab, &ComputedNode)>();
        q.iter(w)
            .find(|(_, t, c)| t.title == "Game" && c.size.x > 0.0)
            .map(|(e, ..)| e)
    })
}

fn tab_scene() -> Finder {
    Arc::new(|w| {
        let mut q = w.query::<(Entity, &StripTab, &ComputedNode)>();
        q.iter(w)
            .find(|(_, t, c)| {
                t.command == StudioCommand::ActivateDocument(ARENA.into()) && c.size.x > 0.0
            })
            .map(|(e, ..)| e)
    })
}

fn button_for(want: fn(&StudioCommand) -> bool) -> Finder {
    Arc::new(move |w| {
        let mut q = w.query::<(Entity, &StudioButton, &ComputedNode)>();
        let hit: Vec<Entity> = q
            .iter(w)
            .filter(|(_, b, c)| want(&b.0) && c.size.x > 0.0)
            .map(|(e, ..)| e)
            .collect();
        hit.into_iter().find(|e| on_screen(w, *e))
    })
}

fn is_add_camera(c: &StudioCommand) -> bool {
    matches!(
        c,
        StudioCommand::Scene(SceneCmd::Create {
            preset: Preset::Camera,
            ..
        })
    )
}

fn is_open_main(c: &StudioCommand) -> bool {
    matches!(c, StudioCommand::OpenDocument { rel, .. } if rel == ARENA)
}

fn cam_menu_button() -> Finder {
    Arc::new(|w| {
        let mut q = w.query_filtered::<(Entity, &ComputedNode), With<PreviewCamButton>>();
        let hit: Vec<Entity> = q
            .iter(w)
            .filter(|(_, c)| c.size.x > 0.0)
            .map(|(e, _)| e)
            .collect();
        hit.into_iter().find(|e| on_screen(w, *e))
    })
}

fn mode_is(m: PreviewMode) -> impl FnMut(&mut World) -> bool {
    move |w| prev(w).mode == m
}

fn stage_px(w: &mut World) -> Option<UVec2> {
    w.query_filtered::<&ComputedNode, With<crate::game_preview::GamePreviewStage>>()
        .iter(w)
        .next()
        .map(|n| n.size().round().as_uvec2())
}

fn mark_draws(w: &mut World) {
    let n = prev(w).draws;
    w.insert_resource(Kept(Pixels {
        hash: n,
        ..default()
    }));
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
    resize(p, "gamepreview", 1440.0, 900.0, false);
    p.act(6, "UX1c: the default layout", |w, _| {
        super::layout2::cmd(w, crate::dock::DockCmd::Reset);
    });
    settle(p, 30);

    // ---- nothing draws while the tab is not on screen -----------------------------------------------
    p.act(
        10,
        "UX1c: the Scene tab is up, the preview is off",
        |w, r| {
            r.ok(!studio(w).view.game, "the Scene tab is the shown one");
            r.ok(
                prev(w).mode == PreviewMode::Hidden,
                format!("the preview is hidden ({:?})", prev(w).mode),
            );
            let cams = scene_cameras(w);
            r.ok(
                cams.len() == 1 && cams.iter().all(|(_, on)| !*on),
                format!("the scene's camera is in the world and off ({cams:?})"),
            );
            mark_draws(w);
        },
    );
    settle(p, 40);
    p.act(4, "UX1c: the counter stood still", |w, r| {
        let before = w.resource::<Kept>().0.hash;
        r.ok(
            prev(w).draws == before,
            format!(
                "no frame was drawn for the preview while hidden ({before} -> {})",
                prev(w).draws
            ),
        );
    });

    // ---- a real click on the Game tab: the scene through its camera ---------------------------------
    click(p, "the Game tab", tab_game());
    p.until(
        "UX1c: the preview shows the scene",
        90,
        mode_is(PreviewMode::Picture),
    );
    settle(p, 40);
    pixels(p, "Volley's camera");
    p.act(4, "UX1c: the picture", |w, r| {
        r.ok(studio(w).view.game, "the Game tab is the shown one");
        let px = read(w);
        let stage = stage_px(w).unwrap_or_default();
        r.ok(
            stage.x > 300 && stage.y > 200,
            format!("the stage has room ({stage})"),
        );
        let want = picture_size(studio(w).view.game_preset, stage);
        r.ok(
            px.size == want && prev(w).size == want,
            format!("the picture has the stage's shape ({} for {want})", px.size),
        );
        r.ok(
            px.lit > 0.03,
            format!(
                "the picture is lit ({:.1}% of it is not black)",
                px.lit * 100.0
            ),
        );
        r.ok(
            px.varied > 0.05,
            format!(
                "and it is not one flat colour ({:.1}% differs from its first pixel)",
                px.varied * 100.0
            ),
        );
        r.ok(
            prev(w).drawn_by.as_deref() == Some("camera"),
            format!("the scene's camera draws ({:?})", prev(w).drawn_by),
        );
        r.ok(
            active_scene_cameras(w) == 1,
            "one scene camera is on, no other",
        );
        // the camera is the scene's own and sees the game layer only
        let cam: Option<Entity> = {
            let mut q = w.query::<(Entity, &SceneEntityId, &Camera)>();
            q.iter(w)
                .find(|(_, i, c)| i.0 == "camera" && c.is_active)
                .map(|(e, ..)| e)
        };
        let layers = cam.and_then(|e| w.get::<RenderLayers>(e).cloned());
        r.ok(
            layers.is_none_or(|l| {
                !l.intersects(&RenderLayers::layer(crate::viewport::LAYER_EDITOR))
                    && !l.intersects(&RenderLayers::layer(crate::viewport::LAYER_OVERLAY))
            }),
            "it sees no editor layer (no grid, gizmo, icon or outline)",
        );
        r.ok(
            cam.is_some_and(|e| {
                w.get::<Projection>(e)
                    .is_some_and(|p| matches!(p, Projection::Orthographic(_)))
            }),
            "it keeps the scene's own projection (orthographic)",
        );
        r.ok(
            named(w, "studio.game.preview").is_some(),
            "the picture is in the tab",
        );
        let label = {
            let mut q = w.query::<&Text>();
            q.iter(w).any(|t| t.0 == "Preview")
        };
        r.ok(label, "the label says Preview");
        let old_card = {
            let mut q = w.query::<&Text>();
            q.iter(w).any(|t| t.0.contains("Game is not running"))
        };
        r.ok(!old_card, "the old card is gone");
        r.ok(
            cam_menu_button()(w).is_none(),
            "with one camera there is no camera menu",
        );
        w.insert_resource(Kept(px));
    });
    p.shot(shots, "ux1c_game_preview_1440");

    // ---- the camera moves in the document: the picture follows ----------------------------------------
    p.act(3, "UX1c: the camera moves in the document", |w, _| {
        crate::check::scmd(
            w,
            SceneCmd::SetTransforms {
                label: "Move the camera".into(),
                edits: vec![prism_studio_core::scene::TransformEdit {
                    id: "camera".into(),
                    translation: Some([5.0, 2.0, 20.0]),
                    rotation: None,
                    scale: None,
                }],
            },
        );
    });
    settle(p, 40);
    pixels(p, "moved");
    p.act(4, "UX1c: the picture changed", |w, r| {
        let (a, b) = (w.resource::<Kept>().0.clone(), read(w));
        r.ok(
            a.hash != b.hash,
            format!(
                "the picture follows the camera (mean {:?} -> {:?})",
                a.mean, b.mean
            ),
        );
        r.ok(b.lit > 0.0, "and it still draws");
    });
    p.act(3, "UX1c: Undo puts the camera back", |w, _| {
        w.write_message(StudioCommand::Undo);
    });
    settle(p, 40);
    pixels(p, "back");
    p.act(4, "UX1c: the first picture again", |w, r| {
        let (a, b) = (w.resource::<Kept>().0.clone(), read(w));
        // (the backdrop moves a little on its own: the mean colour is what is compared)
        let d: f32 = (0..3).map(|i| (a.mean[i] - b.mean[i]).abs()).sum();
        r.ok(
            d < 6.0,
            format!(
                "Undo gives the first picture back (mean {:?} -> {:?})",
                a.mean, b.mean
            ),
        );
    });

    // ---- the resolution is the running game's ---------------------------------------------------------
    p.act(3, "UX1c: 800 x 600", |w, _| {
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(
            GamePreset::P800x600,
        )));
    });
    settle(p, 40);
    p.act(4, "UX1c: a 4:3 picture inside the stage", |w, r| {
        let s = prev(w).size;
        let stage = stage_px(w).unwrap_or_default();
        r.ok(
            (s.x * 3).abs_diff(s.y * 4) <= 8 && s.x <= stage.x && s.y <= stage.y,
            format!("the picture is 4:3 and fits the stage ({s} in {stage})"),
        );
        let pic = w
            .query::<(Entity, &PreviewPart)>()
            .iter(w)
            .find(|(_, p)| **p == PreviewPart::Picture)
            .map(|(e, _)| e);
        if let Some(e) = pic {
            let c = w
                .get::<ComputedNode>(e)
                .map(|c| c.size())
                .unwrap_or_default();
            r.ok(
                (c.x / c.y.max(1.0) - 4.0 / 3.0).abs() < 0.02,
                format!("and it is drawn 4:3 ({c})"),
            );
        }
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(GamePreset::Fit)));
    });
    settle(p, 30);

    // ---- hidden again: no cost -------------------------------------------------------------------------
    click(p, "the scene tab", tab_scene());
    settle(p, 20);
    p.act(4, "UX1c: the Scene tab is up again", |w, r| {
        r.ok(!studio(w).view.game, "the scene tab is the shown one");
        r.ok(
            prev(w).mode == PreviewMode::Hidden,
            format!("the preview is hidden ({:?})", prev(w).mode),
        );
        r.ok(
            active_scene_cameras(w) == 0,
            "no scene camera is on: nothing is drawn for the preview",
        );
        mark_draws(w);
    });
    settle(p, 40);
    p.act(4, "UX1c: ... and it stays off", |w, r| {
        let before = w.resource::<Kept>().0.hash;
        r.ok(
            prev(w).draws == before && active_scene_cameras(w) == 0,
            format!("the counter stood still ({before} -> {})", prev(w).draws),
        );
    });

    // ---- two cameras: the menu ---------------------------------------------------------------------------
    p.act(3, "UX1c: a second camera", |w, _| {
        crate::check::scmd(
            w,
            SceneCmd::Create {
                preset: Preset::Camera,
                parent: None,
            },
        );
    });
    click(p, "the Game tab (two cameras)", tab_game());
    p.until("UX1c: two cameras", 60, |w| {
        prev(w).mode == PreviewMode::Picture && prev(w).cameras.len() == 2
    });
    settle(p, 30);
    p.act(4, "UX1c: the menu button", |w, r| {
        r.ok(
            cam_menu_button()(w).is_some(),
            "with two cameras there is a camera menu",
        );
        let cams: Vec<String> = prev(w).cameras.iter().map(|c| c.id.clone()).collect();
        r.ok(
            cams.first().map(String::as_str) == Some("camera"),
            format!("the scene's own camera is the main one ({cams:?})"),
        );
    });
    pixels(p, "main camera of two");
    p.act(2, "UX1c: remember it", |w, _| {
        let px = read(w);
        w.insert_resource(Kept(px));
    });
    click(p, "the camera menu", cam_menu_button());
    p.act(8, "UX1c: the camera menu lists both", |w, r| {
        let second = prev(w).cameras.get(1).map(|c| c.id.clone());
        r.ok(
            menu_row(w, "cam:camera").is_some(),
            "the menu lists the main camera",
        );
        r.ok(
            second
                .as_ref()
                .is_some_and(|s| menu_row(w, &format!("cam:{s}")).is_some()),
            format!("and the other one ({second:?})"),
        );
        r.ok(
            menu_row(w, "cam:auto").is_some(),
            "and the main-camera rule",
        );
    });
    p.shot(shots, "ux1c_game_camera_menu");
    p.act(2, "UX1c: point at the second camera", |w, _| {
        let second = prev(w).cameras.get(1).map(|c| c.id.clone());
        let row = second.and_then(|s| menu_row(w, &format!("cam:{s}")));
        if let Some(e) = row
            && let Some(at) = super::i3::center_of(w, e)
        {
            super::i3::mouse_to(w, at);
        }
    });
    p.act(3, "UX1c: press", |w, _| {
        super::i3::mouse(w, bevy::input::ButtonState::Pressed);
    });
    p.act(6, "UX1c: release", |w, _| {
        super::i3::mouse(w, bevy::input::ButtonState::Released);
    });
    settle(p, 40);
    p.act(4, "UX1c: the second camera draws", |w, r| {
        let second = prev(w).cameras.get(1).map(|c| c.id.clone());
        r.ok(
            prev(w).drawn_by == second,
            format!("the chosen camera draws ({:?})", prev(w).drawn_by),
        );
        r.ok(active_scene_cameras(w) == 1, "and only one camera is on");
    });
    pixels(p, "second camera");
    p.act(4, "UX1c: a different picture", |w, r| {
        let (a, b) = (w.resource::<Kept>().0.clone(), read(w));
        r.ok(
            a.hash != b.hash,
            format!(
                "the other camera shows something else ({:?} -> {:?})",
                a.mean, b.mean
            ),
        );
    });
    click(p, "the camera menu (again)", cam_menu_button());
    p.act(8, "UX1c: the menu is open", |w, r| {
        r.ok(menu_row(w, "cam:auto").is_some(), "the menu is open");
    });
    click_id(p, "Always the main camera", "menu.cam:auto");
    settle(p, 30);
    p.act(4, "UX1c: the main camera again", |w, r| {
        r.ok(
            prev(w).drawn_by.as_deref() == Some("camera"),
            format!("the main camera draws again ({:?})", prev(w).drawn_by),
        );
    });
    // the second camera goes away with one Undo
    p.act(3, "UX1c: Undo removes the second camera", |w, _| {
        w.write_message(StudioCommand::Undo);
    });
    settle(p, 30);
    p.act(4, "UX1c: one camera again", |w, r| {
        r.ok(
            prev(w).cameras.len() == 1 && cam_menu_button()(w).is_none(),
            format!("one camera, no menu ({} cameras)", prev(w).cameras.len()),
        );
    });

    // ---- no camera: Add camera, undoable ------------------------------------------------------------------
    p.act(3, "UX1c: delete the camera", |w, _| {
        crate::check::scmd(
            w,
            SceneCmd::Select {
                id: "camera".into(),
                extend: false,
                range: false,
            },
        );
        crate::check::scmd(w, SceneCmd::Delete);
    });
    p.until("UX1c: the empty state", 60, mode_is(PreviewMode::NoCamera));
    settle(p, 20);
    p.act(4, "UX1c: no camera", |w, r| {
        r.ok(
            active_scene_cameras(w) == 0 && prev(w).cameras.is_empty(),
            "no camera in the scene, none on",
        );
        r.ok(
            named(w, "studio.game.nocamera").is_some(),
            "the empty state is on screen",
        );
        r.ok(
            button_for(is_add_camera)(w).is_some(),
            "and it has the Add camera button",
        );
    });
    p.shot(shots, "ux1c_game_no_camera");
    click(p, "Add camera", button_for(is_add_camera));
    p.until(
        "UX1c: the camera is there",
        60,
        mode_is(PreviewMode::Picture),
    );
    settle(p, 30);
    p.act(4, "UX1c: a camera was added", |w, r| {
        r.ok(
            prev(w).cameras.len() == 1 && prev(w).drawn_by.is_some(),
            format!("the new camera draws ({:?})", prev(w).drawn_by),
        );
        w.write_message(StudioCommand::Undo);
    });
    p.until(
        "UX1c: one Undo took it away",
        60,
        mode_is(PreviewMode::NoCamera),
    );
    p.act(
        3,
        "UX1c: Undo again brings the scene's camera back",
        |w, r| {
            r.ok(
                prev(w).mode == PreviewMode::NoCamera,
                "Add camera was one undo step",
            );
            w.write_message(StudioCommand::Undo);
        },
    );
    p.until(
        "UX1c: the scene's own camera",
        60,
        mode_is(PreviewMode::Picture),
    );
    p.act(4, "UX1c: the original camera", |w, r| {
        r.ok(
            prev(w).drawn_by.as_deref() == Some("camera"),
            format!("the scene's own camera is back ({:?})", prev(w).drawn_by),
        );
    });

    // ---- no scene: the main scene -------------------------------------------------------------------------
    p.act(3, "UX1c: close the scene", |w, _| {
        w.write_message(StudioCommand::CloseDocument(Some(ARENA.into())));
    });
    p.until("UX1c: no scene", 60, mode_is(PreviewMode::NoScene));
    settle(p, 20);
    p.act(4, "UX1c: the empty state of no scene", |w, r| {
        r.ok(
            named(w, "studio.game.noscene").is_some(),
            "the empty state is on screen",
        );
        r.ok(
            button_for(is_open_main)(w).is_some(),
            "it offers the main scene",
        );
        r.ok(
            active_scene_cameras(w) == 0,
            "nothing is drawn without a scene",
        );
    });
    p.shot(shots, "ux1c_game_no_scene");
    click(p, "Open the main scene", button_for(is_open_main));
    p.until("UX1c: the main scene is open", 60, |w| {
        studio(w).scene.current.as_deref() == Some(ARENA)
    });
    // opening a scene shows its tab: the Game tab again, to see it through the camera
    click(p, "the Game tab (main scene)", tab_game());
    p.until(
        "UX1c: the preview of the main scene",
        90,
        mode_is(PreviewMode::Picture),
    );
    settle(p, 20);

    // ---- Play takes over, Stop returns --------------------------------------------------------------------
    play_and_stop(p);

    // ---- pictures ---------------------------------------------------------------------------------------------
    resize(p, "gamepreview 1728", 1728.0, 957.0, true);
    settle(p, 30);
    p.shot(shots, "ux1c_game_preview_1728");
    resize(p, "gamepreview 864", 864.0, 957.0, false);
    settle(p, 30);
    p.shot(shots, "ux1c_game_preview_864");
    resize(p, "gamepreview back", 1440.0, 900.0, false);
    p.act(2, "UX1c: done", |_, _| {});
}

/// Play on the built Volley, if there is one: the tab shows the game, and Stop gives the preview
/// back.
fn play_and_stop(p: &mut Prog) {
    let Some(exe) = super::s13::exe() else {
        p.act(1, "no Volley build with the studio feature", |_, r| {
            r.ok(
                true,
                "no Volley binary (cargo build --features studio in Volley): Play over the preview is skipped",
            );
        });
        return;
    };
    p.act(2, "UX1c: a game to play", move |w, r| {
        // (the copy of Volley the steps above use plays the binary that is already built)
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
        // the Volley the checks play starts at its round, not at its menu
        // SAFETY: the check is the only thing that reads this, and it is set before Play starts.
        unsafe { std::env::set_var("VOLLEY_NO_MENU", "1") };
        r.ok(
            prev(w).mode == PreviewMode::Picture,
            "the preview shows before Play",
        );
    });
    p.act(3, "UX1c: Play", |w, _| {
        w.write_message(StudioCommand::PlayLastGood);
    });
    p.until("UX1c: the game streams into the tab", 120, |w| {
        super::s13::status(w) == EmbedStatus::Streaming && w.resource::<GameView>().showing()
    });
    p.act(10, "UX1c: Play took the tab over", |w, r| {
        r.ok(
            prev(w).mode == PreviewMode::Hidden,
            format!(
                "the preview is off while the game runs ({:?})",
                prev(w).mode
            ),
        );
        r.ok(
            active_scene_cameras(w) == 0,
            "no scene camera draws in the Studio while the game runs",
        );
        r.ok(
            named(w, "studio.game.picture").is_some() && named(w, "studio.game.preview").is_none(),
            "the tab shows the game's picture, not the preview",
        );
        let label = {
            let mut q = w.query::<&Text>();
            q.iter(w).any(|t| t.0 == "Preview")
        };
        r.ok(!label, "and no Preview label");
    });
    p.act(3, "UX1c: Stop", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.until("UX1c: the game has stopped", 60, |w| {
        studio(w).session().is_some_and(|s| {
            !matches!(
                s.play().state(),
                PlayState::Running { .. } | PlayState::Stopping | PlayState::Starting
            )
        })
    });
    p.until(
        "UX1c: the preview is back",
        90,
        mode_is(PreviewMode::Picture),
    );
    settle(p, 30);
    pixels(p, "after Stop");
    p.act(4, "UX1c: Stop returned to the preview", |w, r| {
        let px = read(w);
        r.ok(
            px.lit > 0.03 && px.varied > 0.05,
            format!("the preview draws again ({:.1}% lit)", px.lit * 100.0),
        );
        r.ok(
            named(w, "studio.game.preview").is_some(),
            "the tab shows the preview",
        );
        r.ok(
            !w.resource::<GameView>().showing(),
            "the game's picture is gone",
        );
    });
}
