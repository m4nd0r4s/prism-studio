//! The scripted check of **UX1a, the viewport's controls**: one bar that never wraps, the axis
//! gizmo, the Show menu with the packs' layers, the packs' tools, the hint, the Pixel card.
//!
//! * At 1728 and 864 px wide the bars are one row, inside the stage, not over each other or over
//!   the axis gizmo; the narrow window shows the right group as one menu.
//! * Every control works under a real pointer: tools, World/Local, the snap magnet and its steps,
//!   the shading, Show and camera menus, Frame, a click on an axis.
//! * Show: a switch of the Viewport section changes what is drawn and is kept in `.prism/show.ron`;
//!   `G` hides everything and brings the choices back.
//! * A pack's tool (the tile map) shows in the bar only while it is relevant, `Esc` leaves it,
//!   its preview goes with its panel or another tool; the one-off tools (Array, Dungeon) are not in
//!   the bar.
//! * Rapier's Colliders and Sensors are two layers: a hidden one is not drawn at all.
//! * The Pixel card does not open on a stray click; the Developer switch in Show lets it.
//!
//! `PRISM_STUDIO_CHECK_ONLY=vpbar` runs it alone; `PRISM_STUDIO_SHOTS=<dir>` keeps the pictures.

use std::fs;
use std::path::PathBuf;

use bevy::ui::{ComputedNode, UiGlobalTransform};

use super::k1::{idle, installed, publish};
use super::viewport::{STAGE, rt};
use super::*;
use crate::ext_ui::{ExtCmd, ExtState};
use crate::viewport::gizmo::{Space, Tool};
use crate::viewport::model::{ShowItem, ViewDir, ViewportCmd};
use crate::viewport::ui::{VpMenu, menu_items};

const ARRAY: &str = "prism.array-tool";
const DUNGEON: &str = "prism.dungeon-gen";
const TILES: &str = "prism.tilemap";
const RAPIER: &str = "prism.physics-rapier";
const SCENE: &str = "assets/vpbar.scene.ron";
const SCENE_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "Vpbar",
    entities: [
        ( id: "wall", name: "Wall",
          components: {
              "Transform": ( translation: (1.0, 0.5, 0.0) ),
              "ShapeMesh": ( shape: Cuboid(2.0, 1.0, 4.0) ),
              "Collider": ( shape: Cuboid(half_extents: (1.0, 0.5, 2.0)) ),
          } ),
        ( id: "zone", name: "Zone",
          components: {
              "Transform": ( translation: (-3.0, 0.5, 0.0) ),
              "Collider": ( shape: Ball(radius: 1.5), sensor: true ),
          } ),
        ( id: "crate", name: "Crate",
          components: {
              "Transform": ( translation: (4.0, 0.5, 2.0) ),
              "ShapeMesh": ( shape: Cuboid(1.0, 1.0, 1.0) ),
          } ),
    ],
)"#;

fn st(w: &World) -> &ExtState {
    w.non_send::<ExtState>()
}

fn vp(w: &World) -> &crate::viewport::model::ViewportSettings {
    &studio(w).viewport
}

/// Where a widget is, in logical pixels.
fn rect(w: &mut World, id: &str) -> Option<Rect> {
    let mut q = w.query::<(&Name, &ComputedNode, &UiGlobalTransform)>();
    q.iter(w).find(|(n, ..)| n.as_str() == id).map(|(_, n, t)| {
        let k = n.inverse_scale_factor();
        Rect::from_center_size(t.translation * k, n.size() * k)
    })
}

fn shown(r: Option<Rect>) -> Option<Rect> {
    r.filter(|r| r.width() > 1.0 && r.height() > 1.0)
}

pub(super) fn overlap(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x - 0.5
        && b.min.x < a.max.x - 0.5
        && a.min.y < b.max.y - 0.5
        && b.min.y < a.max.y - 0.5
}

pub(super) fn inside(a: Rect, outer: Rect) -> bool {
    a.min.x >= outer.min.x - 1.0
        && a.min.y >= outer.min.y - 1.0
        && a.max.x <= outer.max.x + 1.0
        && a.max.y <= outer.max.y + 1.0
}

fn sending(w: &mut World, cmd: StudioCommand) -> Option<Entity> {
    super::k2fix::sending(w, |c| *c == cmd)
}

fn menu_button(w: &mut World, which: VpMenu) -> Option<Entity> {
    let mut q = w.query::<(Entity, &VpMenu)>();
    q.iter(w).find(|(_, m)| **m == which).map(|(e, _)| e)
}

fn vpc(c: ViewportCmd) -> StudioCommand {
    StudioCommand::Viewport(c)
}

fn tool_move(w: &mut World) -> Option<Entity> {
    sending(w, vpc(ViewportCmd::SetTool(Tool::Translate)))
}
fn tool_rotate(w: &mut World) -> Option<Entity> {
    sending(w, vpc(ViewportCmd::SetTool(Tool::Rotate)))
}
fn tool_select(w: &mut World) -> Option<Entity> {
    sending(w, vpc(ViewportCmd::SetTool(Tool::Select)))
}
fn space_button(w: &mut World) -> Option<Entity> {
    let s = vp(w).space;
    let next = if s == Space::World {
        Space::Local
    } else {
        Space::World
    };
    sending(w, vpc(ViewportCmd::SetSpace(next)))
}
fn snap_button(w: &mut World) -> Option<Entity> {
    sending(w, vpc(ViewportCmd::ToggleSnap))
}
fn snap_chevron(w: &mut World) -> Option<Entity> {
    sending(w, vpc(ViewportCmd::ToggleSnapPopover))
}
fn shading_button(w: &mut World) -> Option<Entity> {
    menu_button(w, VpMenu::Shading)
}
fn show_button(w: &mut World) -> Option<Entity> {
    menu_button(w, VpMenu::Show)
}
fn fold_button(w: &mut World) -> Option<Entity> {
    menu_button(w, VpMenu::Fold)
}
fn camera_button(w: &mut World) -> Option<Entity> {
    menu_button(w, VpMenu::Camera)
}
fn frame_button(w: &mut World) -> Option<Entity> {
    sending(
        w,
        vpc(ViewportCmd::Frame(
            crate::viewport::model::FrameWhat::Selection,
        )),
    )
}
fn axis_px(w: &mut World) -> Option<Entity> {
    sending(w, vpc(ViewportCmd::AlignView(ViewDir::PosX)))
}
fn axis_ny(w: &mut World) -> Option<Entity> {
    sending(w, vpc(ViewportCmd::AlignView(ViewDir::NegY)))
}

fn click(p: &mut Prog, what: &'static str, find: fn(&mut World) -> Option<Entity>) {
    super::i6::real_click(p, what, find);
}

fn escape(p: &mut Prog) {
    p.keys(&[], KeyCode::Escape, 3);
}

/// Sets the window's logical size and waits for the stage to follow.
pub(super) fn resize(p: &mut Prog, tag: &'static str, width: f32, height: f32, maximize: bool) {
    // A maximised window ignores a new size, and the window manager answers some time later:
    // leave the maximised state first, then ask for the size, and wait until the window has kept
    // it for two seconds (Bevy shows the size it was given until the window manager answers).
    struct Ask {
        asked: Option<std::time::Instant>,
        steady: Option<std::time::Instant>,
        attempt: u32,
    }
    let ask = std::sync::Mutex::new(Ask {
        asked: None,
        steady: None,
        attempt: 0,
    });
    p.until(&format!("{tag}: the window has its size"), 60, move |w| {
        let mut q = w.query_filtered::<&mut Window, With<PrimaryWindow>>();
        let Ok(mut win) = q.single_mut(w) else {
            return false;
        };
        let mut a = ask.lock().unwrap();
        let on = if maximize {
            win.width() > width - 4.0
        } else {
            (win.width() - width).abs() < 4.0 && (win.height() - height).abs() < 4.0
        };
        if !on {
            a.steady = None;
        } else if a.steady.is_none() {
            a.steady = Some(std::time::Instant::now());
        }
        if a.steady.is_some_and(|t| t.elapsed().as_secs_f32() > 2.0) {
            return true;
        }
        if a.asked.is_none_or(|t| t.elapsed().as_secs_f32() > 3.0) {
            a.asked = Some(std::time::Instant::now());
            a.attempt += 1;
            // odd attempts leave the maximised state, even ones ask for the size
            if a.attempt % 2 == 1 {
                win.set_maximized(false);
            } else if maximize {
                win.set_maximized(true);
            } else {
                win.resolution.set(width, height);
            }
        }
        false
    });
    // the stage stopped changing: the window manager answered (a screen-wide window is slow)
    let last = std::sync::Mutex::new((0.0f32, 0u32));
    p.until(
        &format!("{tag}: the stage follows the window"),
        30,
        move |w| {
            let now = rect(w, "studio.viewport.stage").map_or(0.0, |s| s.width());
            let mut l = last.lock().unwrap();
            if (l.0 - now).abs() < 0.5 {
                l.1 += 1;
            } else {
                *l = (now, 0);
            }
            l.1 > 40
        },
    );
    p.act(2, &format!("{tag}: layout settled"), move |w, r| {
        let (ww, wh, sf) = {
            let mut q = w.query_filtered::<&Window, With<PrimaryWindow>>();
            let win = q.single(w).expect("a window");
            (win.width(), win.height(), win.scale_factor())
        };
        let stage = rect(w, "studio.viewport.stage");
        r.ok(
            (ww - width).abs() < 2.0,
            format!("{tag}: the window is {ww} x {wh} (scale {sf}), the stage {stage:?}"),
        );
    });
}

/// One row, inside the stage, nothing over anything, the right group the right one for the width.
fn layout(p: &mut Prog, tag: &'static str, narrow: bool) {
    p.act(6, &format!("{tag}: the bars are one row"), move |w, r| {
        let stage = rect(w, "studio.viewport.stage");
        let bar = shown(rect(w, "studio.viewport.toolbar"));
        let wide = shown(rect(w, "studio.viewport.view_bar"));
        let fold = shown(rect(w, "studio.viewport.fold_bar"));
        let axis = shown(rect(w, "studio.viewport.axis"));
        let (Some(stage), Some(bar)) = (stage, bar) else {
            r.ok(false, format!("{tag}: the stage and the bar are on screen"));
            return;
        };
        r.ok(
            bar.height() <= 44.0,
            format!(
                "{tag}: the left group is one row ({:.0} px high)",
                bar.height()
            ),
        );
        r.ok(
            inside(bar, stage),
            format!("{tag}: the left group is inside the stage ({bar:?} in {stage:?})"),
        );
        let right = if narrow { fold } else { wide };
        let other = if narrow { wide } else { fold };
        r.ok(
            right.is_some() && other.is_none(),
            format!(
                "{tag}: the right group is the {} one ({:?} / {:?})",
                if narrow { "folded" } else { "wide" },
                wide.map(|r| r.width()),
                fold.map(|r| r.width())
            ),
        );
        if let Some(g) = right {
            r.ok(
                g.height() <= 44.0 && inside(g, stage),
                format!("{tag}: the right group is one row inside the stage ({g:?})"),
            );
            r.ok(
                !overlap(bar, g) && bar.max.x + 4.0 <= g.min.x,
                format!(
                    "{tag}: the groups do not touch ({} vs {})",
                    bar.max.x, g.min.x
                ),
            );
        }
        match axis {
            Some(a) => {
                r.ok(
                    inside(a, stage),
                    format!("{tag}: the axis gizmo is inside the stage ({a:?})"),
                );
                r.ok(
                    !overlap(a, bar) && right.is_none_or(|g| !overlap(a, g)),
                    format!("{tag}: the axis gizmo is over no bar"),
                );
            }
            None => r.ok(false, format!("{tag}: the axis gizmo is on screen")),
        }
    });
}

fn open_menus(w: &mut World) -> usize {
    w.query::<&bevy_prism::inspector::widgets::kit::menu::MenuRoot>()
        .iter(w)
        .count()
}

/// Opens a menu with a real click, looks at it (a picture) and closes it with `Esc`.
fn menu_shot(
    p: &mut Prog,
    shots: &Option<PathBuf>,
    what: &'static str,
    find: fn(&mut World) -> Option<Entity>,
    pic: &'static str,
) {
    click(p, what, find);
    p.act(8, &format!("{what}: the menu is open"), move |w, r| {
        let open = open_menus(w);
        r.ok(open > 0, format!("{what}: a menu is on screen ({open})"));
    });
    p.shot(shots, pic);
    escape(p);
    p.act(6, &format!("{what}: Esc closes it"), move |w, r| {
        let open = open_menus(w);
        r.ok(open == 0, format!("{what}: the menu is closed ({open})"));
    });
}

fn pixel_clicked(w: &mut World) {
    w.write_message(
        bevy_prism::inspector::panels::pixel_card::ScenePixelClicked {
            camera: Entity::PLACEHOLDER,
            pos: UVec2::new(10, 10),
            ui: Vec2::new(400.0, 400.0),
        },
    );
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let root = root.to_path_buf();
    {
        let root = root.clone();
        p.act(2, "UX1a: write the scenes", move |_, _| {
            for (rel, text) in super::viewport::fixtures() {
                let _ = fs::write(root.join(rel), text);
            }
        });
    }
    p.act(3, "UX1a: open the stage in its viewport", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: STAGE.into(),
            line: None,
        });
    });
    p.until("UX1a: the viewport is on screen", 240, |w| {
        let r = rt(w);
        r.surface && r.built_for.as_ref().is_some_and(|b| b.0 == STAGE) && !r.by_id.is_empty()
    });

    // the side docks closed, as the viewport scenario has them (the dock layout is UX1b's)
    p.act(3, "UX1a: hide the left and bottom docks", |w, _| {
        for d in [
            prism_studio_core::dock::Dock::Left,
            prism_studio_core::dock::Dock::Bottom,
        ] {
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Toggle(d)));
        }
    });

    // ---- the narrow window -------------------------------------------------------------------------
    resize(p, "narrow", 864.0, 957.0, false);
    layout(p, "864", true);
    p.shot(shots, "vpbar_864_idle");
    menu_shot(
        p,
        shots,
        "864: the View menu",
        fold_button,
        "vpbar_864_view_menu",
    );
    p.act(4, "864: the folded menu has shading and Show", |w, r| {
        let items = menu_items(VpMenu::Fold, vp(w));
        r.ok(
            items.len() > 8,
            format!(
                "the folded menu lists shading and Show ({} items)",
                items.len()
            ),
        );
    });

    // ---- the wide window ---------------------------------------------------------------------------
    resize(p, "wide", 1728.0, 957.0, true);
    layout(p, "1728", false);
    p.shot(shots, "vpbar_1728_idle");
    controls(p, shots);

    // ---- the packs: the tools in the bar ------------------------------------------------------------
    packs(p, shots, &root);
    pixel(p);
    persistence(p, &root);
    p.act(4, "UX1a: back to the usual size", |w, _| {
        let mut q = w.query_filtered::<&mut Window, With<PrimaryWindow>>();
        if let Ok(mut win) = q.single_mut(w) {
            win.set_maximized(false);
            win.resolution.set(1440.0, 900.0);
        }
    });
}

/// Every control under a real pointer.
fn controls(p: &mut Prog, shots: &Option<PathBuf>) {
    click(p, "the Move tool", tool_move);
    p.act(4, "Move is the tool", |w, r| {
        r.ok(vp(w).tool == Tool::Translate, "the Move button chose Move");
    });
    click(p, "the Rotate tool", tool_rotate);
    p.act(4, "Rotate is the tool", |w, r| {
        r.ok(vp(w).tool == Tool::Rotate, "the Rotate button chose Rotate");
    });
    click(p, "the Select tool", tool_select);
    p.act(4, "Select is the tool", |w, r| {
        r.ok(vp(w).tool == Tool::Select, "the Select button chose Select");
    });
    click(p, "World/Local", space_button);
    p.act(4, "Local space", |w, r| {
        r.ok(vp(w).space == Space::Local, "World became Local");
    });
    click(p, "World/Local again", space_button);
    p.act(4, "World space", |w, r| {
        r.ok(vp(w).space == Space::World, "Local became World");
    });
    // the magnet and its steps
    let snap_before = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let snap_before = snap_before.clone();
        p.act(2, "remember the snap switch", move |w, _| {
            snap_before.store(vp(w).snap_on, std::sync::atomic::Ordering::SeqCst);
        });
    }
    click(p, "the snap magnet", snap_button);
    p.act(4, "the magnet flipped snapping", move |w, r| {
        r.ok(
            vp(w).snap_on != snap_before.load(std::sync::atomic::Ordering::SeqCst),
            "the magnet flipped snapping",
        );
    });
    click(p, "the snap steps' chevron", snap_chevron);
    p.act(6, "the steps' popover is open", |w, r| {
        r.ok(vp(w).snap_open, "the chevron opened the steps");
        let steps = {
            let mut q = w.query::<(&crate::viewport::ui::VpStep, &ComputedNode)>();
            q.iter(w).filter(|(_, n)| n.size().x > 1.0).count()
        };
        r.ok(
            shown(rect(w, "studio.viewport.snap_popover")).is_some() && steps == 3,
            format!("the popover shows the three steps ({steps})"),
        );
        let (pop, stage) = (
            shown(rect(w, "studio.viewport.snap_popover")),
            rect(w, "studio.viewport.stage"),
        );
        if let (Some(pop), Some(stage)) = (pop, stage) {
            r.ok(
                inside(pop, stage),
                format!("the popover is inside the stage ({pop:?})"),
            );
        }
    });
    p.shot(shots, "vpbar_1728_snap");
    escape(p);
    p.act(6, "Esc closes the steps", |w, r| {
        r.ok(!vp(w).snap_open, "Esc closed the popover");
    });
    click(p, "the snap magnet, back as it was", snap_button);
    menu_shot(
        p,
        shots,
        "the Shading menu",
        shading_button,
        "vpbar_1728_shading",
    );
    menu_shot(p, shots, "the Show menu", show_button, "vpbar_1728_show");
    menu_shot(
        p,
        shots,
        "the Camera menu",
        camera_button,
        "vpbar_1728_camera",
    );
    // Show: the Viewport section
    p.act(2, "Show: flip the Viewport section", |w, _| {
        for item in [
            ShowItem::Grid,
            ShowItem::Icons,
            ShowItem::Cameras,
            ShowItem::Lights,
            ShowItem::Stats,
        ] {
            w.write_message(StudioCommand::Viewport(ViewportCmd::ToggleShow(item)));
        }
    });
    p.act(6, "...and they flipped", |w, r| {
        let s = vp(w);
        r.ok(
            !s.grid && !s.icons && !s.cameras && !s.lights && s.stats,
            format!(
                "grid {} icons {} cameras {} lights {} stats {}",
                s.grid, s.icons, s.cameras, s.lights, s.stats
            ),
        );
        for item in [
            ShowItem::Grid,
            ShowItem::Icons,
            ShowItem::Cameras,
            ShowItem::Lights,
            ShowItem::Stats,
        ] {
            w.write_message(StudioCommand::Viewport(ViewportCmd::ToggleShow(item)));
        }
    });
    p.act(6, "...and back", |w, r| {
        let s = vp(w);
        r.ok(
            s.grid && s.icons && s.cameras && s.lights && !s.stats,
            "the Viewport section is as it was",
        );
        let c = crate::viewport::ui::menu_command(VpMenu::Camera, "ortho");
        r.ok(c.is_some(), "the camera menu names Orthographic");
        if let Some(c) = c {
            w.write_message(c);
        }
    });
    p.act(6, "ortho is on", |w, r| {
        r.ok(vp(w).orthographic, "the menu made the camera orthographic");
        w.write_message(StudioCommand::Viewport(ViewportCmd::SetOrthographic(false)));
    });
    click(p, "the axis gizmo's +X ball", axis_px);
    p.act(8, "the camera looks along -X", |w, r| {
        let look = rt(w).cam.rotation() * Vec3::NEG_Z;
        r.ok(
            look.x < -0.9,
            format!("a click on +X looks at the scene from +X ({look:?})"),
        );
    });
    click(p, "the axis gizmo's -Y ball", axis_ny);
    p.act(8, "the camera looks up", |w, r| {
        let look = rt(w).cam.rotation() * Vec3::NEG_Z;
        r.ok(
            look.y > 0.9,
            format!("a click on -Y looks at the scene from below ({look:?})"),
        );
    });
    click(p, "Frame", frame_button);
    p.act(8, "Frame was heard", |w, r| {
        r.ok(
            vp(w).frame_request.is_none(),
            "the Frame request was taken by the camera",
        );
    });
}

fn market_install(p: &mut Prog, id: &'static str, label: &str) {
    p.act(2, &format!("UX1a: install {label}"), move |w, _| {
        super::k1::m(
            w,
            crate::market_ui::MarketCmd::Install {
                id: id.into(),
                version: None,
            },
        );
    });
}

fn market_yes(p: &mut Prog, label: &str) {
    p.until(&format!("UX1a: {label} asks before native code"), 30, |w| {
        studio(w).market.confirm.is_some()
    });
    p.act(2, &format!("UX1a: {label}: yes"), |w, _| {
        w.write_message(StudioCommand::Market(crate::market_ui::MarketCmd::Confirm));
    });
    idle(p, &format!("UX1a: {label} is installed"));
}

fn run_fn(w: &mut World, ext: &str, func: &str, title: &str) {
    w.write_message(StudioCommand::Ext(ExtCmd::Run {
        ext: ext.into(),
        func: func.into(),
        title: title.into(),
    }));
}

/// A click in the middle of the viewport: the keys (G, F, the tool keys) are the viewport's while
/// the pointer is on it.
fn focus_viewport(p: &mut Prog) {
    p.act(3, "click in the viewport", |w, _| {
        if let Some(c) = rect(w, "studio.viewport.stage").map(|r| r.center()) {
            super::i3::mouse_to(w, c + Vec2::new(0.0, 120.0));
        }
    });
    p.act(2, "press", |w, _| {
        super::i3::mouse(w, ButtonState::Pressed);
    });
    p.act(2, "release", |w, _| {
        super::i3::mouse(w, ButtonState::Released);
    });
}

/// The packs: Array, Dungeon, Tile map, Rapier.
fn packs(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    {
        let root = root.to_path_buf();
        p.act(2, "UX1a: publish the packs", move |w, r| {
            for id in [ARRAY, DUNGEON, TILES, RAPIER] {
                let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../packages")
                    .join(id);
                let done = publish(&dir);
                r.ok(done.is_ok(), format!("{id} is published ({done:?})"));
            }
            let _ = fs::write(root.join(SCENE), SCENE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: SCENE.into(),
                line: None,
            });
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.marketplace".into(),
            )));
        });
    }
    p.until("UX1a: the scene is open", 40, |w| {
        studio(w).scene.current.as_deref() == Some(SCENE) && studio(w).scene.scene.is_some()
    });
    market_install(p, ARRAY, "Array");
    idle(p, "UX1a: Array installed");
    market_install(p, DUNGEON, "Dungeon");
    idle(p, "UX1a: Dungeon installed");
    p.act(6, "UX1a: Array and Dungeon are not in the bar", |w, r| {
        r.ok(
            installed(w).len() == 2,
            format!("two packs are installed ({:?})", installed(w)),
        );
        let ids: Vec<_> = vp(w).pack_buttons.iter().map(|b| b.id.clone()).collect();
        r.ok(
            ids.is_empty(),
            format!("no pack button in the bar ({ids:?})"),
        );
        let cmds: Vec<String> = crate::ext_ui::commands_of(w)
            .into_iter()
            .map(|c| c.title)
            .collect();
        r.ok(
            cmds.iter().any(|c| c.starts_with("Array"))
                && cmds.iter().any(|c| c.starts_with("Dungeon")),
            format!("both stay in the palette ({cmds:?})"),
        );
    });
    // Array: its tool and preview obey the panel, another tool and Esc
    p.act(2, "UX1a: open the Array panel", |w, _| {
        w.write_message(StudioCommand::Scene(crate::scene_model::SceneCmd::Select {
            id: "crate".into(),
            extend: false,
            range: false,
        }));
        run_fn(w, ARRAY, "main::open_array", "Array...");
    });
    p.until("UX1a: the Array tool draws its preview", 20, |w| {
        st(w).tool == Some((ARRAY.into(), "array".into())) && !st(w).gizmos.is_empty()
    });
    p.shot(shots, "vpbar_1728_array_tool");
    p.act(2, "UX1a: a Studio tool ends the pack tool", |w, _| {
        w.write_message(StudioCommand::Viewport(ViewportCmd::SetTool(Tool::Rotate)));
    });
    p.act(8, "UX1a: no preview is left behind", |w, r| {
        r.ok(
            st(w).tool.is_none() && st(w).gizmos.is_empty(),
            "the tool and its preview are gone",
        );
        w.write_message(StudioCommand::Viewport(ViewportCmd::SetTool(Tool::Select)));
        run_fn(w, ARRAY, "main::open_array", "Array...");
    });
    p.until("UX1a: the Array tool is back", 20, |w| {
        st(w).tool == Some((ARRAY.into(), "array".into())) && !st(w).gizmos.is_empty()
    });
    escape(p);
    p.act(8, "UX1a: Esc leaves the tool, the preview goes", |w, r| {
        r.ok(
            st(w).tool.is_none() && st(w).gizmos.is_empty(),
            "Esc ended the tool, no preview is left",
        );
        run_fn(w, ARRAY, "main::open_array", "Array...");
    });
    p.until("UX1a: the Array tool is back once more", 20, |w| {
        st(w).tool.is_some() && !st(w).gizmos.is_empty()
    });
    p.act(2, "UX1a: close the Array panel", |w, _| {
        run_fn(w, ARRAY, "main::cancel", "Array: cancel");
    });
    p.act(8, "UX1a: the preview left with the panel", |w, r| {
        r.ok(
            st(w).tool.is_none() && st(w).gizmos.is_empty(),
            "no tool, no preview",
        );
    });

    // the tile map: a real viewport tool, in the bar while it is relevant
    market_install(p, TILES, "the tile map");
    market_yes(p, "the tile map");
    p.act(2, "UX1a: add a map: the tool and its panel open", |w, _| {
        run_fn(w, TILES, "main::add_map", "Tile map");
    });
    p.until("UX1a: the Tile map tool is active", 30, |w| {
        st(w).tool == Some((TILES.into(), "tilemap".into()))
    });
    p.act(10, "UX1a: the bar has the tool, active", |w, r| {
        let b = vp(w).pack_buttons.iter().find(|b| b.id.contains("tilemap"));
        r.ok(
            b.is_some_and(|b| b.active),
            format!("the Tile map button is in the bar and active ({b:?})"),
        );
        r.ok(
            shown(rect(w, "studio.viewport.toolbar")).is_some_and(|b| b.height() <= 44.0),
            "the bar is still one row",
        );
    });
    p.shot(shots, "vpbar_1728_tilemap_tool");
    escape(p);
    p.act(8, "UX1a: Esc leaves the Tile map tool", |w, r| {
        r.ok(st(w).tool.is_none(), "the tool is off");
        r.ok(st(w).gizmos.is_empty(), "no brush preview is left");
        let b = vp(w).pack_buttons.iter().find(|b| b.id.contains("tilemap"));
        r.ok(
            b.is_none_or(|b| !b.active),
            "the button is no longer the active one",
        );
    });
    p.shot(shots, "vpbar_1728_tilemap_idle");

    // Rapier: two layers, each switchable, a hidden one is not drawn
    market_install(p, RAPIER, "Rapier");
    market_yes(p, "Rapier");
    p.until("UX1a: the colliders are drawn", 60, |w| {
        !st(w).overlay.is_empty()
    });
    p.act(6, "UX1a: Show lists Colliders and Sensors", |w, r| {
        let ids: Vec<String> = menu_items(VpMenu::Show, vp(w))
            .iter()
            .filter_map(|i| match i {
                bevy_prism::inspector::widgets::kit::MenuItem::Entry(e) => Some(e.id.to_string()),
                _ => None,
            })
            .collect();
        r.ok(
            ids.iter().any(|i| i.ends_with("/colliders"))
                && ids.iter().any(|i| i.ends_with("/sensors")),
            format!("Colliders and Sensors are in Show ({ids:?})"),
        );
    });
    p.shot(shots, "vpbar_1728_colliders_on");
    menu_shot(
        p,
        shots,
        "Show with the packs",
        show_button,
        "vpbar_1728_show_packs",
    );
    p.act(2, "UX1a: Colliders off in Show", |w, _| {
        w.write_message(StudioCommand::Ext(ExtCmd::ToggleLayer {
            key: format!("{RAPIER}/colliders"),
        }));
    });
    p.until("UX1a: only the sensor is drawn", 30, |w| {
        let o = &st(w).overlay;
        !o.is_empty() && o.iter().all(|g| g.color[0] > g.color[1])
    });
    p.act(2, "UX1a: Sensors off too", |w, _| {
        w.write_message(StudioCommand::Ext(ExtCmd::ToggleLayer {
            key: format!("{RAPIER}/sensors"),
        }));
    });
    p.until("UX1a: nothing is drawn", 30, |w| st(w).overlay.is_empty());
    p.act(2, "UX1a: remember the draw count", |w, _| {
        let draws = st(w).overlay_cost.draws;
        w.insert_resource(Draws(draws));
    });
    p.act(10, "UX1a: no draw was made while hidden", |w, r| {
        let before = w.resource::<Draws>().0;
        r.ok(
            st(w).overlay_cost.draws == before,
            format!(
                "no draw call while hidden ({before} -> {})",
                st(w).overlay_cost.draws
            ),
        );
    });
    p.shot(shots, "vpbar_1728_colliders_off");
    p.act(2, "UX1a: Colliders and Sensors on again", |w, _| {
        for l in ["colliders", "sensors"] {
            w.write_message(StudioCommand::Ext(ExtCmd::ToggleLayer {
                key: format!("{RAPIER}/{l}"),
            }));
        }
    });
    p.until("UX1a: the shapes are back", 30, |w| {
        !st(w).overlay.is_empty()
    });
    // G hides everything and brings the choices back
    focus_viewport(p);
    p.keys(&[], KeyCode::KeyG, 4);
    p.until("UX1a: G hides everything", 30, |w| {
        vp(w).hide_all && st(w).overlay.is_empty()
    });
    p.shot(shots, "vpbar_1728_hide_all");
    p.keys(&[], KeyCode::KeyG, 4);
    p.until("UX1a: G brings it back", 30, |w| {
        !vp(w).hide_all && !st(w).overlay.is_empty() && vp(w).grid
    });
    p.act(2, "UX1a: Only selected, the crate selected", |w, _| {
        w.write_message(StudioCommand::Viewport(ViewportCmd::ToggleOnlySelected));
        w.write_message(StudioCommand::Scene(crate::scene_model::SceneCmd::Select {
            id: "crate".into(),
            extend: false,
            range: false,
        }));
    });
    p.until(
        "UX1a: only the selection's shapes are drawn (the crate has none)",
        30,
        |w| st(w).overlay.is_empty(),
    );
    p.act(2, "UX1a: Only selected off", |w, _| {
        w.write_message(StudioCommand::Viewport(ViewportCmd::ToggleOnlySelected));
    });
    p.until("UX1a: all the shapes again", 30, |w| {
        !st(w).overlay.is_empty()
    });
}

#[derive(Resource)]
struct Draws(u64);

/// A click on no widget (the sky, an inert label) did open Prism's Pixel card: now it does not.
fn pixel(p: &mut Prog) {
    use bevy_prism::inspector::panels::pixel_card::PixelCardState;
    p.act(2, "UX1a: a stray scene-pixel click", |w, _| {
        pixel_clicked(w)
    });
    p.act(10, "UX1a: the Pixel card stays shut", |w, r| {
        let open = w.get_resource::<PixelCardState>().is_some_and(|s| s.open);
        r.ok(!open, "the Pixel card did not open on a stray click");
    });
    p.act(2, "UX1a: Developer > Pixel inspector on", |w, _| {
        w.write_message(StudioCommand::Viewport(ViewportCmd::TogglePixelInspector));
    });
    p.act(4, "UX1a: ...and a click", |w, _| pixel_clicked(w));
    p.act(10, "UX1a: now it opens (on purpose)", |w, r| {
        let on = vp(w).pixel_inspector;
        let open = w.get_resource::<PixelCardState>().is_some_and(|s| s.open);
        r.ok(
            on && open,
            format!("the switch is on ({on}) and the card opens ({open})"),
        );
        w.write_message(StudioCommand::Viewport(ViewportCmd::TogglePixelInspector));
    });
    p.act(10, "UX1a: switching it off shuts the card", |w, r| {
        let open = w.get_resource::<PixelCardState>().is_some_and(|s| s.open);
        r.ok(!vp(w).pixel_inspector && !open, "the card is shut again");
    });
}

/// Show is kept per project.
fn persistence(p: &mut Prog, root: &Path) {
    p.act(2, "UX1a: Show: Cameras off", |w, _| {
        w.write_message(StudioCommand::Viewport(ViewportCmd::ToggleShow(
            ShowItem::Cameras,
        )));
    });
    {
        let root = root.to_path_buf();
        p.act(40, "UX1a: .prism/show.ron holds the choice", move |_, r| {
            let text = fs::read_to_string(root.join(".prism/show.ron")).unwrap_or_default();
            r.ok(
                text.contains("cameras: false"),
                format!("show.ron says cameras are off ({text:?})"),
            );
        });
    }
    p.act(2, "UX1a: Cameras on again", |w, _| {
        w.write_message(StudioCommand::Viewport(ViewportCmd::ToggleShow(
            ShowItem::Cameras,
        )));
    });
    p.act(40, "UX1a: back to defaults", |w, r| {
        r.ok(vp(w).cameras, "cameras are on");
    });
}
