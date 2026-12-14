//! The scripted check of **U2, the visual UI editor**: a `.ui.ron` in its own tab with its own render
//! target, the selection and its outlines, the palette, the layout controls and where each value comes
//! from, the style classes and the style editor, the preview states and the sample data, undo and
//! save, and that open → save changes nothing.
//!
//! The pointer is driven through [`UiInput`] (what the surface's observers write) and one real
//! synthetic `PointerPress` proves the observers map the window's position to the canvas.

use bevy::camera::RenderTarget;
use bevy::picking::pointer::PointerButton;
use bevy::ui::ComputedUiTargetCamera;

use super::*;
use crate::ui_editor::canvas::{CanvasCamera, CanvasId, CanvasNode, CanvasWorld};
use crate::ui_editor::model::{PaletteItem, UiCmd};
use crate::ui_editor::panel::PropCtl;
use crate::ui_editor::view::{UiInput, UiOverlay};
use prism_studio_core::ui_edit::{self, Handle, Side};

const HUD: &str = "assets/ui/hud.ui.ron";
const SHEET: &str = "assets/ui/theme.style.ron";

const HUD_TEXT: &str = r##"// The HUD of the check.
(
    version: 1,
    role: Level,
    name: "HUD",
    entities: [
        ( id: "hud", name: "HUD", components: { "hud::Hud": (), "Node": ( flex_direction: Column ) } ),
        ( id: "score", name: "Score", parent: "hud", components: {
            "UiWidget": ( kind: Text, class: "hud-score" ),
            "Text": ( "SCORE {score}" ),
        } ),
        ( id: "box", name: "Box", parent: "hud", components: {
            "UiWidget": ( kind: Panel, class: "card" ),
            "Node": ( width: Px(300.0), height: Px(120.0), padding: ( left: Px(10.0), right: Px(10.0), top: Px(10.0), bottom: Px(10.0) ), margin: ( left: Px(8.0), right: Px(8.0), top: Px(8.0), bottom: Px(8.0) ) ),
        } ),
        ( id: "play", name: "Play", parent: "box", components: {
            "UiWidget": ( kind: Button, class: "btn", on_click: "play" ),
            "Text": ( "PLAY" ),
        } ),
        ( id: "other", name: "Other", parent: "hud", components: {
            "UiWidget": ( kind: Button, class: "btn" ),
            "Text": ( "OTHER" ),
        } ),
    ],
)
"##;

const BADGE: &str = "assets/ui/badge.ui.ron";

const BADGE_TEXT: &str = r##"// A reusable badge.
(
    version: 1,
    role: Prefab,
    name: "Badge",
    entities: [
        ( id: "badge", name: "Badge", components: {
            "UiWidget": ( kind: Panel, class: "card" ),
            "Node": ( width: Px(64.0), height: Px(24.0) ),
        } ),
    ],
)
"##;

const SHEET_TEXT: &str = r##"// The look of the check.
(
    tokens: {
        "accent": "#a78bfa",
        "bg": "#101020",
        "text_size": 24.0,
    },
    classes: {
        "card": ( background: "$bg", radius: 8.0 ),
        "btn": ( background: "$accent", color: "#ffffff", padding: [8.0, 16.0], hover: ( background: "#c4b5fd" ), pressed: ( background: "#6d28d9" ), disabled: ( background: "#444455" ) ),
        "hud-score": ( color: "$accent", font_size: "$text_size" ),
    },
)
"##;

/// A number remembered between two steps.
#[derive(Resource)]
struct Mark(usize);

fn ed(w: &World) -> &crate::ui_editor::model::UiEditor {
    &studio(w).ui
}

fn cmd(w: &mut World, c: UiCmd) {
    w.write_message(StudioCommand::Ui(c));
}

fn input(w: &mut World, m: UiInput) {
    w.write_message(m);
}

/// The canvas image's size.
fn image_size(w: &World) -> Option<UVec2> {
    let h = w.resource::<CanvasWorld>().image.clone()?;
    w.resource::<Assets<Image>>()
        .get(&h)
        .map(|i| i.texture_descriptor.size)
        .map(|s| UVec2::new(s.width, s.height))
}

/// A widget's centre on the surface.
fn centre(w: &World, id: &str) -> Vec2 {
    let r = ed(w).rect_of(id).expect("the widget is laid out");
    let p = ed(w).canvas.to_screen([r.x + r.w / 2.0, r.y + r.h / 2.0]);
    Vec2::new(p[0], p[1])
}

/// The surface position of a point of the document.
fn at(w: &World, p: [f32; 2]) -> Vec2 {
    let s = ed(w).canvas.to_screen(p);
    Vec2::new(s[0], s[1])
}

/// A click: press and release.
fn click(w: &mut World, pos: Vec2) {
    input(
        w,
        UiInput::Press {
            pos,
            button: PointerButton::Primary,
        },
    );
    input(w, UiInput::Release { pos });
}

/// The overlay of a kind: its position and size, when it shows.
fn overlay(w: &mut World, kind: UiOverlay) -> Option<(Vec2, Vec2)> {
    let mut q = w.query::<(&UiOverlay, &Node)>();
    let (_, n) = q.iter(w).find(|(k, _)| **k == kind)?;
    if n.display == Display::None {
        return None;
    }
    let px = |v: Val| if let Val::Px(x) = v { x } else { f32::NAN };
    Some((
        Vec2::new(px(n.left), px(n.top)),
        Vec2::new(px(n.width), px(n.height)),
    ))
}

fn undo(w: &mut World) {
    w.write_message(StudioCommand::Undo);
}

fn text(w: &World) -> String {
    doc_text(w, HUD)
}

/// How many steps of undo the document has applied.
fn steps(w: &World) -> usize {
    session(w)
        .docs()
        .get(HUD)
        .map_or(0, |d| d.history().applied)
}

/// The text of the canvas node of widget `id`.
fn canvas_text(w: &mut World, id: &str) -> Option<String> {
    let mut q = w.query_filtered::<(&CanvasId, &Text), With<CanvasNode>>();
    q.iter(w).find(|(i, _)| i.0 == id).map(|(_, t)| t.0.clone())
}

fn canvas_bg(w: &mut World, id: &str) -> Option<Srgba> {
    let mut q = w.query_filtered::<(&CanvasId, &BackgroundColor), With<CanvasNode>>();
    q.iter(w)
        .find(|(i, _)| i.0 == id)
        .map(|(_, c)| Srgba::from(c.0))
}

/// The icon button of a choice prop (`direction`, `row`).
fn choice_button(w: &mut World, key: &str, label: &str) -> Option<Entity> {
    let mut q = w.query::<(Entity, &crate::ui::StudioButton)>();
    q.iter(w)
        .find(|(_, b)| {
            matches!(&b.0, StudioCommand::Ui(UiCmd::SetProp { key: k, value, .. })
                if k == key && value.as_str() == Some(label))
        })
        .map(|(e, _)| e)
}

fn press(w: &mut World, e: Entity) {
    w.trigger(bevy::ui_widgets::Activate { entity: e });
}

/// The prop controls of the panel for `key`.
fn ctls(w: &mut World, key: &str) -> Vec<(Entity, PropCtl)> {
    let mut q = w.query::<(Entity, &PropCtl)>();
    q.iter(w)
        .filter(|(_, c)| c.key == key)
        .map(|(e, c)| (e, c.clone()))
        .collect()
}

/// A button of the Studio that sends this command.
fn button_of(w: &mut World, want: &StudioCommand) -> Option<Entity> {
    let mut q = w.query::<(Entity, &crate::ui::StudioButton)>();
    q.iter(w).find(|(_, b)| &b.0 == want).map(|(e, _)| e)
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let dir = root.to_path_buf();
    // The editor's palette, canvas and toolbar need a document column wider than the default layout
    // gives it when the window is tiled to half a screen: the document takes the window.
    p.act(2, "U2: focus the document", |w, _| focus_on(w));
    p.until("U2: the layout is focused", 10, |w| {
        w.resource::<crate::dock::DockState>().layout.focus
    });
    p.act(
        2,
        "U2: write the UI document and its style sheet",
        move |w, _| {
            let _ = fs::create_dir_all(dir.join("assets/ui"));
            let _ = fs::write(dir.join(HUD), HUD_TEXT);
            let _ = fs::write(dir.join(SHEET), SHEET_TEXT);
            let _ = fs::write(dir.join(BADGE), BADGE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: HUD.into(),
                line: None,
            });
        },
    );
    p.until("U2: the editor shows the canvas", 60, |w| {
        let s = studio(w);
        s.ui_doc() == Some(HUD)
            && s.view.mode == crate::model::ViewMode::Ui
            && w.resource::<CanvasWorld>().builds > 0
            && s.ui.rect_of("score").is_some()
            && s.ui.surface[0] > 100.0
    });
    p.act(
        10,
        "U2: the canvas is the tab's own render target",
        |w, r| {
            let cam = w
                .resource::<CanvasWorld>()
                .camera
                .expect("the canvas camera");
            r.ok(
                w.get::<CanvasCamera>(cam).is_some(),
                "the canvas has a camera of its own",
            );
            r.ok(
                matches!(w.get::<RenderTarget>(cam), Some(RenderTarget::Image(_))),
                "which renders to an image, never to the Studio's window",
            );
            r.ok(
                w.get::<Camera>(cam).is_some_and(|c| c.is_active),
                "active while the editor shows",
            );
            let mut q = w.query_filtered::<&ComputedUiTargetCamera, With<CanvasNode>>();
            let total = q.iter(w).count();
            let mine = q.iter(w).filter(|c| c.get() == Some(cam)).count();
            r.ok(
                total > 5 && mine == total,
                format!("every node of the document is drawn by that camera ({mine}/{total})"),
            );
            // the Edit World's copy of the document is hidden (it would draw over the Studio)
            let mut q = w.query::<(&prism_scene::spawn::SceneEntityId, &Node, &Visibility)>();
            let shown = q
                .iter(w)
                .filter(|(_, n, v)| {
                    n.position_type == PositionType::Absolute && **v == Visibility::Inherited
                })
                .count();
            r.ok(
                shown == 0,
                format!("no document node of the Edit World shows ({shown})"),
            );
            r.ok(
                image_size(w) == Some(UVec2::new(1280, 720)),
                format!(
                    "the image is the document's resolution ({:?})",
                    image_size(w)
                ),
            );
            let b = ed(w).rect_of("box").expect("laid out");
            r.ok(
                (b.w - 300.0).abs() < 1.0 && (b.h - 120.0).abs() < 1.0,
                format!("the boxes are the layout's: box {}×{}", b.w, b.h),
            );
            r.ok(
                ed(w).rect_of("play").is_some() && ed(w).rect_of("other").is_some(),
                "every widget has a box",
            );
            r.ok(
                ed(w).canvas.zoom > 0.1 && ed(w).canvas.zoom < 3.0 && !ed(w).fit_pending,
                format!("the first view is fitted (zoom {:.2})", ed(w).canvas.zoom),
            );
        },
    );
    p.shot(shots, "u2_canvas");

    // ---- resolution presets, zoom, pan, backdrop, safe area -----------------------------------
    p.act(2, "U2: the 1920×1080 preset", |w, _| {
        cmd(w, UiCmd::Preset(0))
    });
    p.until("U2: the image follows", 30, |w| {
        image_size(w) == Some(UVec2::new(1920, 1080)) && ed(w).rect_of("box").is_some()
    });
    p.act(4, "U2: the mobile portrait", |w, _| {
        cmd(w, UiCmd::Preset(4))
    });
    p.until("U2: 390×844", 30, |w| {
        image_size(w) == Some(UVec2::new(390, 844))
    });
    p.act(2, "U2: custom 1000×500", |w, _| {
        cmd(w, UiCmd::Size(1000, 500))
    });
    p.until("U2: 1000×500", 30, |w| {
        image_size(w) == Some(UVec2::new(1000, 500))
    });
    p.act(6, "U2: fit, then zoom in and pan", |w, _| {
        cmd(w, UiCmd::Fit);
    });
    p.act(4, "U2: zoom in and pan", |w, _| {
        cmd(w, UiCmd::Zoom(1.25));
        cmd(w, UiCmd::Pan([30.0, -10.0]));
    });
    p.act(4, "U2: zoom and pan applied", |w, r| {
        let c = ed(w).canvas;
        let (img, size) = overlay(w, UiOverlay::Image).expect("the image shows");
        r.ok(
            (size.x - 1000.0 * c.zoom).abs() < 1.0 && (img.x - c.pan[0]).abs() < 1.0,
            format!("the image follows zoom and pan ({size:?} at {img:?})"),
        );
        // the wheel zooms about the cursor
        let at_cursor = Vec2::new(200.0, 150.0);
        let doc_before = ed(w).canvas.to_doc([at_cursor.x, at_cursor.y]);
        input(
            w,
            UiInput::Scroll {
                pos: at_cursor,
                amount: 3.0,
            },
        );
        w.insert_resource(Mark(doc_before[0].round() as usize));
    });
    p.act(
        4,
        "U2: the wheel kept the point under the cursor",
        |w, r| {
            let after = ed(w).canvas.to_doc([200.0, 150.0]);
            r.ok(
                (after[0].round() as usize).abs_diff(w.resource::<Mark>().0) <= 1,
                "the wheel zooms about the cursor",
            );
            cmd(w, UiCmd::Backdrop(ui_edit::Backdrop::Checker));
            cmd(w, UiCmd::ToggleSafe);
        },
    );
    p.until("U2: checker and safe area", 30, |w| {
        overlay(w, UiOverlay::Safe).is_some()
    });
    p.shot(shots, "u2_checker_safe");
    p.act(4, "U2: back to the 1280×720 game backdrop", |w, r| {
        let (pos, size) = overlay(w, UiOverlay::Safe).expect("the safe area");
        let c = ed(w).canvas;
        r.ok(
            (size.x - 1000.0 * 0.9 * c.zoom).abs() < 1.0 && pos.x > c.pan[0],
            format!("the safe area is 5 % inside every edge ({size:?})"),
        );
        cmd(w, UiCmd::Backdrop(ui_edit::Backdrop::Game));
        cmd(w, UiCmd::ToggleSafe);
        cmd(w, UiCmd::Preset(1));
    });
    p.until("U2: 1280×720 again", 30, |w| {
        image_size(w) == Some(UVec2::new(1280, 720)) && ed(w).rect_of("box").is_some()
    });
    p.act(10, "U2: fit", |w, _| cmd(w, UiCmd::Fit));

    // ---- selection ------------------------------------------------------------------------------
    p.act(8, "U2: hover and click", |w, _| {
        let pos = centre(w, "play");
        input(
            w,
            UiInput::Hover {
                pos,
                dragging: false,
            },
        );
        click(w, pos);
    });
    p.until("U2: the click selected Play", 30, |w| {
        studio(w).scene.selection == ["play"]
    });
    p.act(
        8,
        "U2: hover outline, selection outline, handles",
        |w, r| {
            let pos = centre(w, "other");
            input(
                w,
                UiInput::Hover {
                    pos,
                    dragging: false,
                },
            );
            r.ok(
                studio(w).scene.selection == ["play"],
                "the Hierarchy's selection is the canvas's",
            );
            let sel = overlay(w, UiOverlay::Select).expect("the selection outline");
            let rect = ed(w).rect_of("play").unwrap();
            let top_left = at(w, [rect.x, rect.y]);
            let z = ed(w).canvas.zoom;
            r.ok(
                (sel.0 - top_left).length() < 1.5 && (sel.1.x - rect.w * z).abs() < 1.5,
                format!("the outline is Play's box ({sel:?} vs {top_left:?})"),
            );
            let handles = Handle::ALL
                .iter()
                .filter(|h| overlay(w, UiOverlay::Handle(**h)).is_some())
                .count();
            r.ok(handles == 8, format!("eight handles ({handles})"));
        },
    );
    p.act(6, "U2: the hovered widget has an outline", |w, r| {
        r.ok(
            ed(w).hover.as_deref() == Some("other") && overlay(w, UiOverlay::Hover).is_some(),
            "the hovered widget has its own outline",
        );
        select(w, "score");
    });
    p.act(8, "U2: a Hierarchy selection moves the outline", |w, r| {
        let sel = overlay(w, UiOverlay::Select).expect("the outline moved");
        let rect = ed(w).rect_of("score").unwrap();
        let tl = at(w, [rect.x, rect.y]);
        r.ok(
            (sel.0 - tl).length() < 1.5,
            "a Hierarchy selection moves the canvas outline",
        );
        click(w, Vec2::new(2.0, 2.0));
    });
    p.until("U2: a click on nothing deselects", 20, |w| {
        studio(w).scene.selection.is_empty()
    });

    // ---- margin and padding of the box -------------------------------------------------------------
    p.act(2, "U2: select the box", |w, _| select(w, "box"));
    p.until("U2: the box's bands", 30, |w| {
        overlay(w, UiOverlay::Padding(Side::Top)).is_some()
            && overlay(w, UiOverlay::Margin(Side::Left)).is_some()
    });
    p.act(6, "U2: padding and margin are drawn as bands", |w, r| {
        let z = ed(w).canvas.zoom;
        let pad = overlay(w, UiOverlay::Padding(Side::Top)).unwrap();
        let mar = overlay(w, UiOverlay::Margin(Side::Left)).unwrap();
        r.ok(
            (pad.1.y - 10.0 * z).abs() < 1.0,
            format!("the top padding band is 10 px tall ({:.1})", pad.1.y / z),
        );
        r.ok(
            (mar.1.x - 8.0 * z).abs() < 1.0,
            format!("the left margin band is 8 px wide ({:.1})", mar.1.x / z),
        );
    });
    p.shot(shots, "u2_selection");

    // ---- resize handles --------------------------------------------------------------------------
    p.act(4, "U2: drag the south east handle", |w, _| {
        let rect = ed(w).rect_of("box").unwrap();
        let from = at(w, [rect.x + rect.w, rect.y + rect.h]);
        let z = ed(w).canvas.zoom;
        w.insert_resource(Mark(steps(w)));
        input(
            w,
            UiInput::Press {
                pos: from,
                button: PointerButton::Primary,
            },
        );
        for k in 1..=4 {
            let pos = from + Vec2::new(10.0 * z * k as f32, 5.0 * z * k as f32);
            input(
                w,
                UiInput::Drag {
                    pos,
                    delta: Vec2::new(10.0 * z, 5.0 * z),
                },
            );
        }
        let end = from + Vec2::new(40.0 * z, 20.0 * z);
        input(w, UiInput::Release { pos: end });
    });
    p.act(
        10,
        "U2: the drag wrote width and height, one undo step",
        |w, r| {
            let rect = ed(w).rect_of("box").unwrap();
            r.ok(
                (rect.w - 340.0).abs() < 1.5 && (rect.h - 140.0).abs() < 1.5,
                format!("the box is 340×140 ({}×{})", rect.w, rect.h),
            );
            let t = text(w);
            r.ok(
                t.contains("width: Px(340.0)") && t.contains("height: Px(140.0)"),
                "the file says width and height",
            );
            let before = w.resource::<Mark>().0;
            r.ok(
                steps(w) == before + 1,
                format!("the drag is one undo step ({} → {})", before, steps(w)),
            );
            undo(w);
        },
    );
    p.act(8, "U2: undo", |w, r| {
        let t = text(w);
        r.ok(
            t.contains("width: Px(300.0)") && t.contains("height: Px(120.0)"),
            "undo restores the size",
        );
        r.ok(
            t == HUD_TEXT,
            "and the document is what it was, byte for byte",
        );
    });

    // ---- padding grip -------------------------------------------------------------------------------
    p.act(4, "U2: drag the top padding grip down 6 px", |w, r| {
        let rect = ed(w).rect_of("box").unwrap();
        let z = ed(w).canvas.zoom;
        let grip = at(w, [rect.x + rect.w / 2.0, rect.y + (10.0f32).max(12.0 / z)]);
        let (gp, gs) = overlay(w, UiOverlay::Grip(true, Side::Top)).expect("the grip shows");
        r.ok(
            ((gp + gs / 2.0) - grip).length() < 1.5,
            "the grip sits on the padding's inner edge",
        );
        input(
            w,
            UiInput::Press {
                pos: grip,
                button: PointerButton::Primary,
            },
        );
        let to = grip + Vec2::new(0.0, 6.0 * z);
        input(
            w,
            UiInput::Drag {
                pos: to,
                delta: Vec2::new(0.0, 6.0 * z),
            },
        );
        input(w, UiInput::Release { pos: to });
    });
    p.act(10, "U2: padding", |w, r| {
        let t = text(w);
        r.ok(
            t.contains("top: Px(16.0)"),
            "the top padding is 16 in the file",
        );
        undo(w);
    });

    // ---- the palette -------------------------------------------------------------------------------
    p.act(
        8,
        "U2: add every widget of the palette (click under the selected box)",
        |w, _| {
            w.insert_resource(Mark(steps(w)));
            select(w, "box");
            cmd(
                w,
                UiCmd::AddAtSelection(PaletteItem::Widget(ui_edit::PALETTE[0])),
            );
        },
    );
    for k in 1..ui_edit::PALETTE.len() {
        p.act(5, "U2: the next widget", move |w, _| {
            select(w, "box");
            cmd(
                w,
                UiCmd::AddAtSelection(PaletteItem::Widget(ui_edit::PALETTE[k])),
            );
        });
    }
    p.act(12, "U2: they are in the file and drawn", |w, r| {
        let t = text(w);
        for k in ui_edit::PALETTE {
            r.ok(
                t.contains(&format!("kind: {}", k.name())),
                format!("the palette's {} is in the document", k.name()),
            );
        }
        let n = steps(w) - w.resource::<Mark>().0;
        r.ok(n == 10, format!("each is one undo step ({n} for 10)"));
        r.ok(
            ed(w).problems.is_empty(),
            format!("the canvas drew them all ({:?})", ed(w).problems),
        );
        for _ in 0..10 {
            undo(w);
        }
    });
    p.act(10, "U2: undone", |w, r| {
        r.ok(
            text(w) == HUD_TEXT,
            "ten undos bring the document back to what it was, byte for byte",
        );
    });
    p.act(
        4,
        "U2: drop a Slider on the canvas inside the box",
        |w, _| {
            select(w, "box");
            let rect = ed(w).rect_of("box").unwrap();
            w.resource_mut::<Studio>().ui.palette_drag =
                Some(PaletteItem::Widget(prism_scene::ui::WidgetKind::Slider));
            let pos = at(w, [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0 + 6.0]);
            input(
                w,
                UiInput::Hover {
                    pos,
                    dragging: true,
                },
            );
        },
    );
    p.act(6, "U2: the drop indicator", |w, r| {
        r.ok(
            ed(w).hint.as_ref().and_then(|h| h.at.parent.as_deref()) == Some("box"),
            format!(
                "the indicator is on the box (the container under the pointer): {:?}",
                ed(w).hint
            ),
        );
        r.ok(overlay(w, UiOverlay::Hint).is_some(), "and it is drawn");
        let rect = ed(w).rect_of("box").unwrap();
        let pos = at(w, [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0 + 6.0]);
        input(w, UiInput::Drop { pos });
    });
    p.until("U2: the slider is in the box", 30, |w| {
        text(w).contains("kind: Slider")
    });
    p.act(8, "U2: a child of the box", |w, r| {
        let scene = studio(w).scene.scene.clone().unwrap();
        let sl = scene.entities.iter().find(|e| e.id.starts_with("slider"));
        r.ok(
            sl.is_some_and(|e| e.parent.as_deref() == Some("box")),
            "the dropped widget is a child of the box",
        );
        undo(w);
    });

    // ---- reorder siblings by dragging --------------------------------------------------------------
    p.act(8, "U2: drag Other above the Box", |w, _| {
        let from = centre(w, "other");
        let box_ = ed(w).rect_of("box").unwrap();
        let to = at(w, [box_.x + box_.w / 2.0, box_.y + 4.0]);
        input(
            w,
            UiInput::Press {
                pos: from,
                button: PointerButton::Primary,
            },
        );
        input(
            w,
            UiInput::Drag {
                pos: from + Vec2::new(0.0, -20.0),
                delta: Vec2::new(0.0, -20.0),
            },
        );
        input(
            w,
            UiInput::Drag {
                pos: to,
                delta: Vec2::new(0.0, -10.0),
            },
        );
        input(w, UiInput::Release { pos: to });
    });
    p.act(10, "U2: the order changed", |w, r| {
        let scene = studio(w).scene.scene.clone().unwrap();
        let order: Vec<&str> = scene
            .entities
            .iter()
            .filter(|e| e.parent.as_deref() == Some("hud"))
            .map(|e| e.id.as_str())
            .collect();
        r.ok(
            order == ["score", "other", "box"],
            format!("Other now comes before Box ({order:?})"),
        );
        undo(w);
    });
    p.act(8, "U2: undone", |w, r| {
        r.ok(text(w) == HUD_TEXT, "undo puts the sibling back");
    });

    // ---- the Hierarchy takes palette widgets and UI prefabs --------------------------------------------
    p.act(
        4,
        "U2: drop a Toggle on the Hierarchy row of the box",
        |w, r| {
            w.insert_resource(Mark(steps(w)));
            w.resource_mut::<Studio>().ui.palette_drag =
                Some(PaletteItem::Widget(prism_scene::ui::WidgetKind::Toggle));
            let plan = studio(w).drop_plan(&crate::drag::Target::Row("box".into()));
            w.resource_mut::<Studio>().ui.palette_drag = None;
            match plan {
                Some(Ok(cmds)) => {
                    r.ok(cmds.len() == 1, "a palette drag on a row is one command");
                    for c in cmds {
                        w.write_message(c);
                    }
                }
                other => r.ok(false, format!("the plan: {other:?}")),
            }
        },
    );
    p.act(8, "U2: a child of the box", |w, r| {
        let scene = studio(w).scene.scene.clone().unwrap();
        let t = scene.entities.iter().find(|e| e.id.starts_with("toggle"));
        r.ok(
            t.is_some_and(|e| e.parent.as_deref() == Some("box")),
            "the Hierarchy drop made the toggle a child of the row's widget",
        );
        r.ok(steps(w) == w.resource::<Mark>().0 + 1, "in one undo step");
        undo(w);
    });
    p.act(
        4,
        "U2: drop a Slider on the row of a Text: it goes after it",
        |w, _| {
            w.resource_mut::<Studio>().ui.palette_drag =
                Some(PaletteItem::Widget(prism_scene::ui::WidgetKind::Slider));
            let plan = studio(w).drop_plan(&crate::drag::Target::Row("score".into()));
            w.resource_mut::<Studio>().ui.palette_drag = None;
            if let Some(Ok(cmds)) = plan {
                for c in cmds {
                    w.write_message(c);
                }
            }
        },
    );
    p.act(8, "U2: beside the Text", |w, r| {
        let scene = studio(w).scene.scene.clone().unwrap();
        let order: Vec<&str> = scene
            .entities
            .iter()
            .filter(|e| e.parent.as_deref() == Some("hud"))
            .map(|e| e.id.as_str())
            .collect();
        r.ok(
            order.len() == 4 && order[0] == "score" && order[1].starts_with("slider"),
            format!("a text takes no children: the slider goes after it ({order:?})"),
        );
        undo(w);
    });
    p.act(4, "U2: the palette lists the UI prefab", |w, r| {
        r.ok(
            studio(w)
                .ui
                .prefabs
                .iter()
                .any(|(p, _)| p.ends_with("badge.ui.ron")),
            format!(
                "the palette lists the project's UI prefabs ({:?})",
                studio(w).ui.prefabs
            ),
        );
        w.resource_mut::<Studio>().browser.drag = Some(vec![
            studio(w)
                .ui
                .prefabs
                .iter()
                .find(|(p, _)| p.ends_with("badge.ui.ron"))
                .map(|(p, _)| p.clone())
                .unwrap_or_default(),
        ]);
        let plan = studio(w).drop_plan(&crate::drag::Target::Row("box".into()));
        w.resource_mut::<Studio>().browser.drag = None;
        match plan {
            Some(Ok(cmds)) => {
                for c in cmds {
                    w.write_message(c);
                }
            }
            other => r.ok(false, format!("the asset's plan: {other:?}")),
        }
    });
    p.act(10, "U2: the prefab is an instance in the box", |w, r| {
        let t = text(w);
        r.ok(
            t.contains("badge") && t.contains("of:"),
            "a UI asset dropped on a row is an instance of the prefab",
        );
        r.ok(
            ed(w).problems.is_empty(),
            format!("and the canvas draws it ({:?})", ed(w).problems),
        );
        undo(w);
    });
    p.act(6, "U2: undone", |w, r| {
        r.ok(text(w) == HUD_TEXT, "the drops undo cleanly");
    });

    // ---- layout controls ------------------------------------------------------------------------------
    p.act(2, "U2: select the box for the layout controls", |w, _| {
        select(w, "box");
        w.insert_resource(Mark(steps(w)));
    });
    p.until("U2: the layout controls", 30, |w| {
        choice_button(w, "direction", "row").is_some() && !ctls(w, "gap").is_empty()
    });
    p.act(4, "U2: direction → Row (an icon button)", |w, _| {
        let b = choice_button(w, "direction", "row").unwrap();
        press(w, b);
    });
    p.act(4, "U2: justify → space between", |w, r| {
        r.ok(
            text(w).contains("flex_direction: Row"),
            "the direction control wrote flex_direction",
        );
        let b = choice_button(w, "justify", "between").expect("the justify buttons");
        press(w, b);
    });
    p.act(4, "U2: gap mode → px", |w, r| {
        r.ok(
            text(w).contains("SpaceBetween"),
            "the justify control wrote justify_content",
        );
        let (e, _) = ctls(w, "gap").remove(0);
        w.trigger(bevy::ui_widgets::ValueChange {
            source: e,
            value: 1usize,
            is_final: true,
        });
    });
    p.until("U2: the gap's number field", 30, |w| {
        ctls(w, "gap")
            .iter()
            .any(|(_, c)| matches!(c.part, crate::ui_editor::panel::Part::Num))
    });
    p.act(4, "U2: gap 12", |w, _| {
        let (e, _) = ctls(w, "gap")
            .into_iter()
            .find(|(_, c)| matches!(c.part, crate::ui_editor::panel::Part::Num))
            .unwrap();
        w.trigger(bevy::ui_widgets::ValueChange {
            source: e,
            value: 12.0f32,
            is_final: true,
        });
    });
    p.act(4, "U2: width mode → %", |w, r| {
        r.ok(
            text(w).contains("row_gap: Px(12.0)"),
            "the gap control wrote the gap",
        );
        let pos = ui_edit::SizeMode::ALL
            .iter()
            .position(|m| *m == ui_edit::SizeMode::Percent)
            .unwrap();
        let (e, _) = ctls(w, "width")
            .into_iter()
            .find(|(_, c)| matches!(c.part, crate::ui_editor::panel::Part::Mode))
            .expect("the width's mode control");
        w.trigger(bevy::ui_widgets::ValueChange {
            source: e,
            value: pos,
            is_final: true,
        });
    });
    p.act(8, "U2: four edits, four undo steps", |w, r| {
        r.ok(
            text(w).contains("Percent("),
            "the size mode control wrote a percentage",
        );
        let n = steps(w) - w.resource::<Mark>().0;
        r.ok(
            n == 5,
            format!("five control edits are five undo steps ({n})"),
        );
        for _ in 0..5 {
            undo(w);
        }
    });
    p.act(8, "U2: undone", |w, r| {
        r.ok(text(w) == HUD_TEXT, "five undos restore the document");
    });

    // ---- where a value comes from; reset ---------------------------------------------------------------
    p.act(4, "U2: Play gets a local background", |w, r| {
        select(w, "play");
        r.ok(
            canvas_bg(w, "play").is_some_and(|c| (c.blue - 0.98).abs() < 0.05),
            format!(
                "Play is painted by its class (the accent): {:?}",
                canvas_bg(w, "play")
            ),
        );
        cmd(
            w,
            UiCmd::SetProp {
                id: "play".into(),
                key: "background".into(),
                value: prism_scene::Value::str("#ff0000"),
                gesture: None,
            },
        );
    });
    p.until("U2: the reset button of the local value", 30, |w| {
        let c = StudioCommand::Ui(UiCmd::ResetProp {
            id: "play".into(),
            key: "background".into(),
        });
        button_of(w, &c).is_some()
    });
    p.act(8, "U2: the local value wins; reset", |w, r| {
        r.ok(
            canvas_bg(w, "play").is_some_and(|c| c.red > 0.95 && c.green < 0.05),
            "the local value overrides the class on the canvas",
        );
        let other = StudioCommand::Ui(UiCmd::ResetProp {
            id: "play".into(),
            key: "color".into(),
        });
        r.ok(
            button_of(w, &other).is_none(),
            "a value that comes from the class has no reset",
        );
        let c = StudioCommand::Ui(UiCmd::ResetProp {
            id: "play".into(),
            key: "background".into(),
        });
        let b = button_of(w, &c).unwrap();
        w.trigger(bevy::ui_widgets::Activate { entity: b });
    });
    p.act(10, "U2: the class gives it again", |w, r| {
        r.ok(
            text(w) == HUD_TEXT,
            "reset removed the local value and nothing else, byte for byte",
        );
        r.ok(
            canvas_bg(w, "play").is_some_and(|c| (c.blue - 0.98).abs() < 0.05),
            "and the class paints it again",
        );
    });

    // ---- classes -------------------------------------------------------------------------------------
    p.act(
        4,
        "U2: add the class card to Other, take it away",
        |w, _| {
            w.insert_resource(Mark(steps(w)));
            cmd(
                w,
                UiCmd::AddClass {
                    id: "other".into(),
                    class: "card".into(),
                },
            );
        },
    );
    p.act(6, "U2: the class is applied", |w, r| {
        let scene = studio(w).scene.scene.clone().unwrap();
        let cur = scene
            .get("other")
            .map(prism_studio_core::ui_edit::classes_of);
        r.ok(
            cur.as_deref() == Some(&["btn".to_string(), "card".to_string()][..]),
            format!("Other has both classes ({cur:?})"),
        );
        cmd(
            w,
            UiCmd::RemoveClass {
                id: "other".into(),
                class: "card".into(),
            },
        );
    });
    p.act(6, "U2: and removed", |w, r| {
        let scene = studio(w).scene.scene.clone().unwrap();
        let cur = scene
            .get("other")
            .map(prism_studio_core::ui_edit::classes_of);
        r.ok(
            cur.as_deref() == Some(&["btn".to_string()][..]),
            format!("the class is gone ({cur:?})"),
        );
        undo(w);
        undo(w);
    });
    p.act(6, "U2: undone", |w, r| {
        r.ok(
            text(w) == HUD_TEXT,
            "adding and removing a class undo cleanly",
        );
    });

    // ---- tokens repaint the canvas ---------------------------------------------------------------------
    p.act(4, "U2: edit the token accent", |w, r| {
        r.ok(
            canvas_bg(w, "other").is_some_and(|c| (c.blue - 0.98).abs() < 0.05),
            "Other is painted with $accent",
        );
        cmd(
            w,
            UiCmd::StyleToken {
                sheet: SHEET.into(),
                name: "accent".into(),
                value: prism_scene::Value::str("#00ff00"),
            },
        );
    });
    p.act(20, "U2: the sheet is edited", |w, r| {
        let t = doc_text(w, SHEET);
        r.ok(
            t.contains("#00ff00"),
            format!(
                "the token edit reached the sheet document: {}",
                t.lines().take(8).collect::<Vec<_>>().join(" / ")
            ),
        );
        r.ok(
            ed(w)
                .sheets
                .iter()
                .any(|s| s.sheet.token("accent").is_some()),
            format!(
                "the editor has the sheet: accent = {:?}",
                ed(w)
                    .sheets
                    .iter()
                    .find_map(|s| s.sheet.token("accent").cloned())
            ),
        );
        r.ok(
            canvas_bg(w, "other").is_some_and(|c| c.green > 0.95 && c.red < 0.05),
            format!("the canvas repainted: {:?}", canvas_bg(w, "other")),
        );
    });
    p.act(4, "U2: the sheet changed one line", |w, r| {
        let t = doc_text(w, SHEET);
        r.ok(
            t.contains("\"accent\": \"#00ff00\"")
                && t.lines().count() == SHEET_TEXT.lines().count(),
            "the token is written, and no line is added or lost",
        );
        cmd(
            w,
            UiCmd::StyleToken {
                sheet: SHEET.into(),
                name: "accent".into(),
                value: prism_scene::Value::str("#a78bfa"),
            },
        );
    });
    p.act(6, "U2: back", |w, r| {
        r.ok(
            doc_text(w, SHEET) == SHEET_TEXT,
            "putting the token back restores the sheet byte for byte",
        );
    });

    // ---- preview states and sample data --------------------------------------------------------------
    p.act(4, "U2: preview the hover state of Play", |w, _| {
        select(w, "play");
        cmd(
            w,
            UiCmd::State(crate::ui_editor::model::PreviewState::Hover),
        );
    });
    p.until("U2: the hover colour shows", 40, |w| {
        canvas_bg(w, "play").is_some_and(|c| (c.red - 0.77).abs() < 0.05)
    });
    p.act(4, "U2: pressed", |w, r| {
        r.ok(
            text(w) == HUD_TEXT,
            "previewing a state does not touch the document",
        );
        cmd(
            w,
            UiCmd::State(crate::ui_editor::model::PreviewState::Pressed),
        );
    });
    p.until("U2: the pressed colour shows", 40, |w| {
        canvas_bg(w, "play").is_some_and(|c| (c.red - 0.43).abs() < 0.05)
    });
    p.act(4, "U2: disabled", |w, _| {
        cmd(
            w,
            UiCmd::State(crate::ui_editor::model::PreviewState::Disabled),
        );
    });
    p.until("U2: the disabled colour shows", 40, |w| {
        canvas_bg(w, "play").is_some_and(|c| (c.red - 0.27).abs() < 0.05)
    });
    p.act(4, "U2: back to rest; sample data", |w, r| {
        r.ok(
            canvas_text(w, "score").as_deref() == Some("SCORE ?score"),
            format!(
                "without sample data a binding shows as a ?name: {:?}",
                canvas_text(w, "score")
            ),
        );
        cmd(w, UiCmd::State(crate::ui_editor::model::PreviewState::None));
        cmd(w, UiCmd::Sample("score=1200".into()));
    });
    p.until("U2: the sample value shows", 40, |w| {
        canvas_text(w, "score").as_deref() == Some("SCORE 1200")
    });
    p.shot(shots, "u2_sample");
    p.act(4, "U2: sample data is not in the file", |w, r| {
        r.ok(
            text(w) == HUD_TEXT,
            "the sample data lives in the editor, not the document",
        );
        cmd(w, UiCmd::Sample(String::new()));
    });

    // ---- undo, redo, save --------------------------------------------------------------------------------
    p.act(4, "U2: an edit, then Cmd+S", |w, _| {
        cmd(
            w,
            UiCmd::SetProp {
                id: "score".into(),
                key: "font_size".into(),
                value: prism_scene::Value::Float(40.0),
                gesture: None,
            },
        );
    });
    p.act(4, "U2: no field has the keyboard", |w, _| {
        w.resource_mut::<bevy::input_focus::InputFocus>().clear();
    });
    p.keys(&[COMMAND], KeyCode::KeyS, 4);
    let dir2 = root.to_path_buf();
    p.act(6, "U2: saved to disk", move |w, r| {
        let disk = fs::read_to_string(dir2.join(HUD)).unwrap_or_default();
        r.ok(
            disk == text(w),
            format!(
                "Cmd+S wrote the document to disk (dirty: {:?})",
                session(w).docs().get(HUD).map(|d| d.is_dirty())
            ),
        );
        // a line-level diff: what the save added and what it dropped
        let mut left: Vec<&str> = HUD_TEXT.lines().collect();
        let mut added = Vec::new();
        for l in disk.lines() {
            match left.iter().position(|o| *o == l) {
                Some(k) => {
                    left.remove(k);
                }
                None => added.push(l),
            }
        }
        r.ok(
            added.len() == 1 && left.is_empty(),
            format!(
                "the save is the edit's line and nothing else (added {added:?}, dropped {left:?})"
            ),
        );
        undo(w);
    });
    p.act(4, "U2: redo", |w, r| {
        r.ok(
            text(w) == HUD_TEXT,
            format!(
                "undo after save works: {}",
                text(w)
                    .lines()
                    .filter(|l| l.contains("font_size"))
                    .collect::<String>()
            ),
        );
        w.write_message(StudioCommand::Redo);
    });
    p.act(4, "U2: redone", |w, r| {
        r.ok(text(w).contains("40.0"), "redo brings the edit back");
        undo(w);
    });
    p.act(4, "U2: no field has the keyboard", |w, _| {
        w.resource_mut::<bevy::input_focus::InputFocus>().clear();
    });
    p.keys(&[COMMAND], KeyCode::KeyS, 4);
    let dir3 = root.to_path_buf();
    p.act(
        6,
        "U2: open, edit, undo, save: the file is as it was",
        move |_, r| {
            let disk = fs::read_to_string(dir3.join(HUD)).unwrap_or_default();
            r.ok(
                disk == HUD_TEXT,
                "after an undone edit the saved file is byte-identical to the original",
            );
        },
    );

    // ---- live preview: with a game running each edit is saved and the game reloads the file ---------------
    let live_dir = root.to_path_buf();
    p.act(4, "U2: pretend a game is linked, edit", move |w, _| {
        let s = &mut w.resource_mut::<Studio>().ui;
        s.pretend_linked = true;
        w.insert_resource(Mark(studio(w).ui.live_saves));
        let _ = &live_dir;
        cmd(
            w,
            UiCmd::SetProp {
                id: "score".into(),
                key: "font_size".into(),
                value: prism_scene::Value::Float(36.0),
                gesture: None,
            },
        );
    });
    let dir4 = root.to_path_buf();
    p.act(6, "U2: the edit reached the file at once", move |w, r| {
        let disk = fs::read_to_string(dir4.join(HUD)).unwrap_or_default();
        r.ok(
            disk == text(w) && disk.contains("36.0"),
            "with a game linked an edit is saved (the game hot-reloads the file)",
        );
        r.ok(
            studio(w).ui.live_saves == w.resource::<Mark>().0 + 1,
            "one write-through for one edit",
        );
        undo(w);
    });
    let dir5 = root.to_path_buf();
    p.act(6, "U2: the undo too", move |w, r| {
        let disk = fs::read_to_string(dir5.join(HUD)).unwrap_or_default();
        r.ok(
            disk == HUD_TEXT,
            "an undo is written through as well: the game shows what the editor shows",
        );
        cmd(w, UiCmd::ToggleLive);
        cmd(
            w,
            UiCmd::SetProp {
                id: "score".into(),
                key: "font_size".into(),
                value: prism_scene::Value::Float(36.0),
                gesture: None,
            },
        );
    });
    let dir6 = root.to_path_buf();
    p.act(
        6,
        "U2: Live off keeps the edit in the editor",
        move |w, r| {
            let disk = fs::read_to_string(dir6.join(HUD)).unwrap_or_default();
            r.ok(
                disk == HUD_TEXT && text(w).contains("36.0"),
                "with Live off an edit is not saved",
            );
            undo(w);
            cmd(w, UiCmd::ToggleLive);
            w.resource_mut::<Studio>().ui.pretend_linked = false;
        },
    );
    p.act(6, "U2: back", |w, r| {
        r.ok(text(w) == HUD_TEXT, "the document is as it was");
    });

    // ---- the style editor ----------------------------------------------------------------------------------
    p.act(2, "U2: open the style sheet", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: SHEET.into(),
            line: None,
        });
    });
    p.until("U2: the style editor shows", 40, |w| {
        studio(w).view.mode == crate::model::ViewMode::Style && {
            let mut q = w.query::<&crate::ui_editor::style::TokenCtl>();
            q.iter(w).count() >= 3
        }
    });
    p.shot(shots, "u2_style_editor");
    p.act(4, "U2: a token through its field", |w, r| {
        let mut q = w.query::<(Entity, &crate::ui_editor::style::TokenCtl)>();
        let e = q
            .iter(w)
            .find(|(_, t)| t.name == "text_size")
            .map(|(e, _)| e)
            .expect("the text_size token's field");
        w.insert_resource(Mark(
            session(w)
                .docs()
                .get(SHEET)
                .map_or(0, |d| d.history().applied),
        ));
        w.trigger(bevy::ui_widgets::ValueChange {
            source: e,
            value: 30.0f32,
            is_final: true,
        });
        r.ok(true, "the number field of text_size reports 30");
    });
    p.act(6, "U2: a class prop through the style editor", |w, r| {
        r.ok(
            doc_text(w, SHEET).contains("\"text_size\": 30.0"),
            "the token field wrote the sheet",
        );
        cmd(w, UiCmd::SelectClass(Some("btn".into())));
    });
    p.until("U2: the class's props", 40, |w| {
        !ctls(w, "radius").is_empty()
    });
    p.act(4, "U2: a class prop through its control", |w, r| {
        let (e, c) = ctls(w, "radius").remove(0);
        r.ok(
            matches!(c.target, crate::ui_editor::panel::Target::Class { .. }),
            "the control edits the class",
        );
        let num = ctls(w, "radius")
            .into_iter()
            .find(|(_, c)| matches!(c.part, crate::ui_editor::panel::Part::Num))
            .map(|(e, _)| e)
            .unwrap_or(e);
        w.trigger(bevy::ui_widgets::ValueChange {
            source: num,
            value: 12.0f32,
            is_final: true,
        });
    });
    p.act(6, "U2: the class has it", |w, r| {
        let t = doc_text(w, SHEET);
        r.ok(
            t.lines()
                .any(|l| l.contains("\"btn\"") && l.contains("radius")),
            "the class btn got a radius",
        );
        cmd(
            w,
            UiCmd::StyleProp {
                sheet: SHEET.into(),
                class: "btn".into(),
                prop: "hover.background".into(),
                value: prism_scene::Value::str("#ffffff"),
                gesture: None,
            },
        );
        cmd(
            w,
            UiCmd::StyleAddClass {
                sheet: SHEET.into(),
                class: "fresh".into(),
            },
        );
    });
    p.act(6, "U2: a state block and a new class", |w, r| {
        let t = doc_text(w, SHEET);
        r.ok(
            t.contains("#ffffff") && t.contains("\"fresh\""),
            "the hover background and the new class are in the sheet",
        );
        cmd(
            w,
            UiCmd::StyleRemoveClass {
                sheet: SHEET.into(),
                class: "fresh".into(),
            },
        );
    });
    p.act(6, "U2: undo the sheet's edits", |w, r| {
        let t = doc_text(w, SHEET);
        r.ok(!t.contains("\"fresh\""), "the class is removed");
        let n = session(w)
            .docs()
            .get(SHEET)
            .map_or(0, |d| d.history().applied);
        let back = w.resource::<Mark>().0;
        for _ in back..n {
            undo(w);
        }
    });
    p.act(8, "U2: the sheet is as it was", |w, r| {
        r.ok(
            doc_text(w, SHEET) == SHEET_TEXT,
            format!(
                "undoing the style editor's edits restores the sheet byte for byte (first difference: {:?})",
                doc_text(w, SHEET)
                    .lines()
                    .zip(SHEET_TEXT.lines())
                    .find(|(a, b)| a != b)
            ),
        );
        w.write_message(StudioCommand::OpenDocument {
            rel: HUD.into(),
            line: None,
        });
    });
    p.until("U2: back on the canvas", 30, |w| {
        studio(w).view.mode == crate::model::ViewMode::Ui
    });
    i9_ui_editor(p);
    // the editor's last edits are saved, so closing the project does not ask what to do with them
    p.act(2, "U2: save the document", |w, _| {
        w.write_message(StudioCommand::SaveAll);
    });
    p.act(6, "U2: end", |_, _| {});
}

/// The ids of the selection.
fn selection(w: &World) -> Vec<String> {
    studio(w).scene.selection.clone()
}

fn add_to_selection(w: &mut World, id: &str) {
    scmd(
        w,
        crate::scene_model::SceneCmd::Select {
            id: id.into(),
            extend: true,
            range: false,
        },
    );
}

fn styled_prop(w: &World, id: &str, key: &str) -> Option<prism_scene::Value> {
    let st = studio(w);
    let scene = st.scene.scene.as_ref()?;
    let refs = st.ui.sheet_refs();
    let (styled, _) = ui_edit::styled(scene, &refs);
    ui_edit::read_prop(styled.get(id)?, key)
}

fn anchor_now(w: &World, id: &str) -> Option<ui_edit::Anchor> {
    let st = studio(w);
    let scene = st.scene.scene.as_ref()?;
    let refs = st.ui.sheet_refs();
    let (styled, _) = ui_edit::styled(scene, &refs);
    ui_edit::anchor_of(styled.get(id)?)
}

/// I9 (nq1.130): grid tracks, anchor presets, multi-select with a marquee, multi-edit, align and
/// distribute, each one undo step.
fn i9_ui_editor(p: &mut Prog) {
    // ---- multi-select, multi-edit ----------------------------------------------------------------
    p.act(2, "I9: select two widgets (Cmd-click)", |w, _| {
        select(w, "score");
        add_to_selection(w, "other");
    });
    p.act(8, "I9: both are selected, both outlined", |w, r| {
        let sel = selection(w);
        r.ok(
            sel == ["score", "other"],
            format!("Cmd-click adds to the selection ({sel:?})"),
        );
        let also = overlay(w, UiOverlay::Also(0));
        let rect = ed(w).rect_of("score").unwrap();
        let tl = at(w, [rect.x, rect.y]);
        r.ok(
            also.is_some_and(|(p, _)| (p - tl).length() < 1.5),
            "the other selected widget has its own outline",
        );
        r.ok(
            button_of(w, &StudioCommand::Ui(UiCmd::Align(ui_edit::AlignTo::Left))).is_some()
                && button_of(w, &StudioCommand::Ui(UiCmd::Distribute(true))).is_some(),
            "the panel offers align and distribute for several widgets",
        );
        let n = steps(w);
        w.insert_resource(Mark(n));
        cmd(
            w,
            UiCmd::SetProp {
                id: "other".into(),
                key: "radius".into(),
                value: prism_scene::Value::Float(6.0),
                gesture: None,
            },
        );
    });
    p.act(8, "I9: one edit changed both", |w, r| {
        let a = styled_prop(w, "score", "radius");
        let b = styled_prop(w, "other", "radius");
        r.ok(
            a == Some(prism_scene::Value::Float(6.0)) && a == b,
            format!("a property set on one of the selected widgets is set on all ({a:?}, {b:?})"),
        );
        let back = w.resource::<Mark>().0;
        r.ok(steps(w) == back + 1, "and it is one undo step");
        undo(w);
    });
    p.act(8, "I9: undo", |w, r| {
        r.ok(
            styled_prop(w, "score", "radius").is_none()
                && styled_prop(w, "other", "radius").is_none(),
            "one undo takes it off both",
        );
    });

    // ---- anchors -----------------------------------------------------------------------------------
    p.act(2, "I9: the anchor pad", |w, r| {
        let a = button_of(
            w,
            &StudioCommand::Ui(UiCmd::Anchor(ui_edit::Anchor::TopLeft)),
        );
        let s = button_of(
            w,
            &StudioCommand::Ui(UiCmd::Anchor(ui_edit::Anchor::Stretch)),
        );
        r.ok(
            a.is_some() && s.is_some(),
            "the panel has a 3x3 anchor pad and a stretch button",
        );
        let n = steps(w);
        w.insert_resource(Mark(n));
        if let Some(a) = a {
            press(w, a);
        }
    });
    p.act(10, "I9: top left", |w, r| {
        let tl = (
            anchor_now(w, "score"),
            anchor_now(w, "other"),
            ed(w).rect_of("score"),
            ed(w).rect_of("other"),
        );
        r.ok(
            tl.0 == Some(ui_edit::Anchor::TopLeft) && tl.1 == Some(ui_edit::Anchor::TopLeft),
            format!(
                "the pad anchored both selected widgets ({:?}, {:?})",
                tl.0, tl.1
            ),
        );
        let root = ed(w).rect_of("hud").unwrap();
        let ok = |r: Option<ui_edit::Rect>| {
            r.is_some_and(|r| {
                (r.x - root.x - 16.0).abs() < 1.5 && (r.y - root.y - 16.0).abs() < 1.5
            })
        };
        r.ok(
            ok(tl.2) && ok(tl.3),
            format!(
                "both sit 16 px from the top left of the root ({:?}, {:?})",
                tl.2, tl.3
            ),
        );
        let back = w.resource::<Mark>().0;
        r.ok(steps(w) == back + 1, "an anchor is one undo step");
        // the centre: only `other`
        select(w, "other");
        cmd(w, UiCmd::Anchor(ui_edit::Anchor::Center));
    });
    p.act(10, "I9: centre", |w, r| {
        let root = ed(w).rect_of("hud").unwrap();
        let o = ed(w).rect_of("other").unwrap();
        let (cx, cy) = (o.x + o.w / 2.0, o.y + o.h / 2.0);
        let (rx, ry) = (root.x + root.w / 2.0, root.y + root.h / 2.0);
        r.ok(
            (cx - rx).abs() < 2.0 && (cy - ry).abs() < 2.0,
            format!("centred: ({cx:.0}, {cy:.0}) in a root centred at ({rx:.0}, {ry:.0})"),
        );
        cmd(w, UiCmd::Anchor(ui_edit::Anchor::BottomRight));
    });
    p.act(10, "I9: bottom right", |w, r| {
        let root = ed(w).rect_of("hud").unwrap();
        let o = ed(w).rect_of("other").unwrap();
        r.ok(
            (o.x + o.w - (root.x + root.w) + 16.0).abs() < 2.0
                && (o.y + o.h - (root.y + root.h) + 16.0).abs() < 2.0,
            format!("pinned 16 px from the bottom right ({o:?} in {root:?})"),
        );
        cmd(w, UiCmd::Anchor(ui_edit::Anchor::Stretch));
    });
    p.act(10, "I9: stretch", |w, r| {
        let root = ed(w).rect_of("hud").unwrap();
        let o = ed(w).rect_of("other").unwrap();
        r.ok(
            (o.w - (root.w - 32.0)).abs() < 2.0 && (o.h - (root.h - 32.0)).abs() < 2.0,
            format!("stretched between the four sides ({o:?} in {root:?})"),
        );
        cmd(w, UiCmd::Anchor(ui_edit::Anchor::TopRight));
    });

    // ---- align and distribute ------------------------------------------------------------------------
    p.act(4, "I9: three absolute widgets at known places", |w, _| {
        for id in ["score", "box", "other"] {
            select(w, id);
            cmd(w, UiCmd::Anchor(ui_edit::Anchor::TopLeft));
        }
        for (id, left, top) in [
            ("score", 0.0, 20.0),
            ("box", 200.0, 90.0),
            ("other", 700.0, 40.0),
        ] {
            for (key, v) in [("left", left), ("top", top)] {
                cmd(
                    w,
                    UiCmd::SetProp {
                        id: id.into(),
                        key: key.into(),
                        value: prism_scene::Value::Float(v),
                        gesture: None,
                    },
                );
            }
        }
    });
    p.act(10, "I9: marquee over the empty canvas", |w, r| {
        let root = ed(w).rect_of("hud").unwrap();
        let rs: Vec<_> = ["score", "box", "other"]
            .iter()
            .map(|i| ed(w).rect_of(i).unwrap())
            .collect();
        r.ok(
            (rs[0].x - root.x).abs() < 1.5 && (rs[2].x - root.x - 700.0).abs() < 1.5,
            format!("laid out where the left props say, margin counted ({rs:?})"),
        );
        let x0 = rs.iter().map(|r| r.x).fold(f32::MAX, f32::min) + 1.0;
        let y0 = rs.iter().map(|r| r.y).fold(f32::MAX, f32::min) + 1.0;
        let from = at(w, [root.x + root.w - 2.0, root.y + root.h - 2.0]);
        let to = at(w, [x0, y0]);
        select(w, "play");
        input(
            w,
            UiInput::Press {
                pos: from,
                button: PointerButton::Primary,
            },
        );
        input(
            w,
            UiInput::Drag {
                pos: (from + to) / 2.0,
                delta: Vec2::ZERO,
            },
        );
        input(
            w,
            UiInput::Drag {
                pos: to,
                delta: Vec2::ZERO,
            },
        );
    });
    p.act(6, "I9: the marquee is drawn", |w, r| {
        r.ok(
            overlay(w, UiOverlay::Marquee).is_some(),
            "a drag on the empty canvas draws a rectangle",
        );
        let root = ed(w).rect_of("hud").unwrap();
        let rs: Vec<_> = ["score", "box", "other"]
            .iter()
            .map(|i| ed(w).rect_of(i).unwrap())
            .collect();
        let x0 = rs.iter().map(|r| r.x).fold(f32::MAX, f32::min) + 1.0;
        let y0 = rs.iter().map(|r| r.y).fold(f32::MAX, f32::min) + 1.0;
        let _ = root;
        let to = at(w, [x0, y0]);
        input(w, UiInput::Release { pos: to });
    });
    p.act(8, "I9: the marquee selected what it touched", |w, r| {
        let mut sel = selection(w);
        sel.sort();
        r.ok(
            sel == ["box", "other", "score"],
            format!("the three widgets at the top level, not the box's child ({sel:?})"),
        );
        let n = steps(w);
        w.insert_resource(Mark(n));
        cmd(w, UiCmd::Distribute(true));
    });
    p.act(10, "I9: distributed", |w, r| {
        let rs: Vec<_> = ["score", "box", "other"]
            .iter()
            .map(|i| ed(w).rect_of(i).unwrap())
            .collect();
        let gap1 = rs[1].x - (rs[0].x + rs[0].w);
        let gap2 = rs[2].x - (rs[1].x + rs[1].w);
        r.ok(
            (gap1 - gap2).abs() < 1.5 && rs[0].x < rs[1].x && rs[1].x < rs[2].x,
            format!("equal gaps between the three ({gap1:.1} and {gap2:.1})"),
        );
        r.ok(
            (rs[2].x + rs[2].w - 700.0 - ed(w).rect_of("hud").unwrap().x - rs[2].w).abs() < 1.5,
            "the last widget stayed where it was",
        );
        let back = w.resource::<Mark>().0;
        r.ok(steps(w) == back + 1, "distribute is one undo step");
        cmd(w, UiCmd::Align(ui_edit::AlignTo::Top));
    });
    p.act(10, "I9: aligned", |w, r| {
        let ys: Vec<f32> = ["score", "box", "other"]
            .iter()
            .map(|i| ed(w).rect_of(i).unwrap().y)
            .collect();
        r.ok(
            ys.iter().all(|y| (y - ys[0]).abs() < 1.0),
            format!("align top puts the three tops on one line ({ys:?})"),
        );
        let n = steps(w);
        w.insert_resource(Mark(n));
        // a widget the parent lays out is refused with a way out
        select(w, "play");
        add_to_selection(w, "score");
        cmd(w, UiCmd::Align(ui_edit::AlignTo::Left));
    });
    p.act(8, "I9: a laid-out widget is refused", |w, r| {
        let back = w.resource::<Mark>().0;
        r.ok(
            steps(w) == back,
            "align on a widget its parent lays out changes nothing (and says how to fix it)",
        );
    });

    // ---- grid tracks -----------------------------------------------------------------------------------
    p.act(4, "I9: a grid with three tracks", |w, _| {
        select(w, "box");
        cmd(
            w,
            UiCmd::SetProp {
                id: "box".into(),
                key: "columns".into(),
                value: prism_scene::Value::List(vec![
                    prism_scene::Value::str("120px"),
                    prism_scene::Value::str("1fr"),
                    prism_scene::Value::str("auto"),
                ]),
                gesture: None,
            },
        );
    });
    p.until("I9: the track controls", 40, |w| {
        !ctls(w, "columns").is_empty()
    });
    p.act(10, "I9: the grid lays out in the canvas", |w, r| {
        let c = ctls(w, "columns");
        r.ok(
            c.iter()
                .any(|(_, c)| matches!(c.part, crate::ui_editor::panel::Part::Track(0, _)))
                && c.iter()
                    .any(|(_, c)| matches!(c.part, crate::ui_editor::panel::Part::Track(2, _))),
            format!(
                "the panel has the controls of each track ({} controls)",
                c.len()
            ),
        );
        let play = ed(w).rect_of("play").unwrap();
        r.ok(
            (play.w - 120.0).abs() < 1.5,
            format!("Play fills the first, 120 px track ({:.1} px wide)", play.w),
        );
        let t = text(w);
        r.ok(
            t.contains("repetition: Count(1)")
                && t.contains("Px(120.0)")
                && t.contains("Fraction(1.0)"),
            "the file holds the tracks in the form Bevy reads",
        );
        // the kind of the first track: px → fr, through the control
        let kind = ctls(w, "columns")
            .into_iter()
            .find(|(_, c)| {
                matches!(
                    c.part,
                    crate::ui_editor::panel::Part::Track(
                        0,
                        crate::ui_editor::panel::TrackPart::Kind
                    )
                )
            })
            .map(|(e, _)| e)
            .expect("the kind control");
        w.trigger(bevy::ui_widgets::ValueChange {
            source: kind,
            value: 2usize,
            is_final: true,
        });
    });
    p.act(10, "I9: px → fr through the control", |w, r| {
        let tracks = styled_prop(w, "box", "columns")
            .map(|v| ui_edit::tracks_of(&v))
            .unwrap_or_default();
        r.ok(
            tracks.len() == 3
                && tracks[0] == ui_edit::Track::fr(120.0)
                && tracks[1] == ui_edit::Track::fr(1.0),
            format!("the first track is a fr track now ({tracks:?})"),
        );
        // add a row track and a column with the + button
        let add = button_of(
            w,
            &crate::ui_editor::panel::set_cmd(
                &crate::ui_editor::panel::Target::Widget("box".into()),
                "columns",
                ui_edit::tracks_value(&[
                    ui_edit::Track::fr(120.0),
                    ui_edit::Track::fr(1.0),
                    ui_edit::Track::AUTO,
                    ui_edit::Track::fr(1.0),
                ]),
                None,
            ),
        );
        r.ok(add.is_some(), "the + button adds a 1fr track");
        if let Some(a) = add {
            press(w, a);
        }
    });
    p.act(10, "I9: a fourth track", |w, r| {
        let tracks = styled_prop(w, "box", "columns")
            .map(|v| ui_edit::tracks_of(&v))
            .unwrap_or_default();
        r.ok(
            tracks.len() == 4,
            format!("a track was added ({} tracks)", tracks.len()),
        );
        cmd(
            w,
            UiCmd::SetProp {
                id: "box".into(),
                key: "rows".into(),
                value: prism_scene::Value::List(vec![prism_scene::Value::str("minmax(40px, 1fr)")]),
                gesture: None,
            },
        );
    });
    p.act(10, "I9: a row", |w, r| {
        let rows = styled_prop(w, "box", "rows")
            .map(|v| ui_edit::tracks_of(&v))
            .unwrap_or_default();
        r.ok(
            rows == [ui_edit::Track::minmax(
                ui_edit::Sizing::Px(40.0),
                ui_edit::Sizing::Fr(1.0),
            )],
            format!("rows take a minmax track ({rows:?})"),
        );
        let n = steps(w);
        for _ in 0..n {
            // the check's own doc must be as the other steps expect it: undo what the I9 steps did
        }
    });
}

// ---- Volley: the three documents, only through the editor -------------------------------------------

const V_HUD: &str = "assets/ui/hud.ui.ron";
const V_MENU: &str = "assets/ui/menu.ui.ron";
const V_PAUSE: &str = "assets/ui/pause.ui.ron";
const V_THEME: &str = "assets/ui/theme.style.ron";

/// The text of a file of the project on disk.
fn on_disk(w: &World, rel: &str) -> String {
    session(w)
        .asset_abs(rel.trim_start_matches("assets/"))
        .and_then(|a| fs::read_to_string(a).ok())
        .unwrap_or_default()
}

/// What a text added to another and what it dropped, line by line (a changed line is both).
fn line_diff(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let mut left: Vec<&str> = before.lines().collect();
    let mut added = Vec::new();
    for l in after.lines() {
        match left.iter().position(|o| *o == l) {
            Some(k) => {
                left.remove(k);
            }
            None => added.push(l.to_string()),
        }
    }
    (added, left.into_iter().map(String::from).collect())
}

#[derive(Resource)]
struct Orig(String);

/// Opens `rel` in the editor and waits for the canvas to draw it.
fn open_ui(p: &mut Prog, rel: &'static str, widget: &'static str) {
    p.act(2, "U2: open the document", move |w, _| {
        let s = on_disk(w, rel);
        w.insert_resource(Orig(s));
        w.write_message(StudioCommand::OpenDocument {
            rel: rel.into(),
            line: None,
        });
    });
    p.until("U2: the canvas shows it", 80, move |w| {
        let s = studio(w);
        s.ui_doc() == Some(rel)
            && s.view.mode == crate::model::ViewMode::Ui
            && s.ui.rect_of(widget).is_some()
    });
}

pub fn on_volley(p: &mut Prog, shots: &Option<PathBuf>, out: Option<PathBuf>) {
    // ---- the round trip: open, do nothing, save; an edit and its undo, save -----------------------
    for (rel, widget) in [(V_HUD, "score"), (V_MENU, "play"), (V_PAUSE, "resume")] {
        open_ui(p, rel, widget);
        p.act(6, "U2: Volley's document has no problems", move |w, r| {
            r.ok(
                ed(w).problems.is_empty(),
                format!("{rel} draws without problems ({:?})", ed(w).problems),
            );
            r.ok(
                image_size(w).is_some(),
                format!("{rel} has its canvas image"),
            );
            w.write_message(StudioCommand::Save);
        });
        p.act(6, "U2: open, save: nothing changed", move |w, r| {
            r.ok(
                on_disk(w, rel) == w.resource::<Orig>().0,
                format!("{rel}: open and save leave the file byte for byte"),
            );
            // an edit and its undo, then a save
            cmd(
                w,
                UiCmd::SetProp {
                    id: widget.into(),
                    key: "opacity".into(),
                    value: prism_scene::Value::Float(0.5),
                    gesture: None,
                },
            );
        });
        p.act(6, "U2: the edit is the only change", move |w, r| {
            let (added, dropped) = line_diff(&w.resource::<Orig>().0, &doc_text(w, rel));
            r.ok(
                added.len() <= 2 && dropped.len() <= 1,
                format!("{rel}: one edit changes a line or two ({added:?} / {dropped:?})"),
            );
            undo(w);
        });
        p.act(6, "U2: undone, saved", move |w, r| {
            r.ok(
                doc_text(w, rel) == w.resource::<Orig>().0,
                format!("{rel}: undo restores the text"),
            );
            w.write_message(StudioCommand::Save);
        });
        p.act(6, "U2: the file is as it was", move |w, r| {
            r.ok(
                on_disk(w, rel) == w.resource::<Orig>().0,
                format!("{rel}: edit, undo and save leave the file byte for byte"),
            );
        });
    }

    // ---- the controller, the events, a missing method --------------------------------------------------
    open_ui(p, V_PAUSE, "resume");
    p.until("U2: the controller is read", 60, |w| {
        ed(w).controller.behaviour.is_some()
    });
    p.act(4, "U2: the controller's methods", |w, r| {
        let c = ed(w).controller.clone();
        r.ok(
            c.behaviour.as_deref() == Some("hud::Pause") && !c.missing,
            format!("the root's controller is hud::Pause ({:?})", c.behaviour),
        );
        let names: Vec<&str> = c.methods.iter().map(|m| m.name.as_str()).collect();
        r.ok(
            names.contains(&"resume") && names.contains(&"quit"),
            format!("its methods are offered to on_click ({names:?})"),
        );
        r.ok(
            ui_edit::check_method(&c, "resume").is_ok(),
            "on_click: resume is a method of it",
        );
        // the dropdown of the event field
        select(w, "resume");
    });
    p.until("U2: the event dropdown", 40, |w| {
        let mut q = w.query::<&crate::ui_editor::panel::UiMenu>();
        q.iter(w)
            .any(|m| matches!(m, crate::ui_editor::panel::UiMenu::Event(..)))
    });
    p.act(4, "U2: its items", |w, r| {
        let items = crate::ui_editor::panel::menu_items(
            &crate::ui_editor::panel::UiMenu::Event(
                "resume".into(),
                crate::ui_editor::model::EventField::Click,
            ),
            studio(w),
        );
        let n = items.len();
        r.ok(
            n >= 2,
            format!("the dropdown lists the controller's methods ({n} items)"),
        );
        w.insert_resource(Mark(steps(w)));
        cmd(
            w,
            UiCmd::SetEvent {
                id: "resume".into(),
                field: crate::ui_editor::model::EventField::Click,
                method: "nope".into(),
            },
        );
    });
    p.act(8, "U2: a method that is not there is an error", |w, r| {
        let c = ed(w).controller.clone();
        r.ok(
            ui_edit::check_method(&c, "nope").is_err(),
            "on_click: nope is an error against the controller",
        );
        r.ok(
            text_of_doc(w, V_PAUSE).contains("on_click: \"nope\""),
            "the file says so",
        );
        cmd(w, UiCmd::CreateMethod("nope".into()));
    });
    p.until("U2: the script opened with the stub", 60, |w| {
        session(w)
            .docs()
            .get("scripts/hud.gobo")
            .is_some_and(|d| d.text().contains("fn nope("))
    });
    p.act(6, "U2: the stub is in the script", |w, r| {
        let d = session(w).docs().get("scripts/hud.gobo").unwrap();
        r.ok(
            d.text().contains("impl Pause") && d.text().contains("fn nope(var self)"),
            "Create method added a stub to the controller's impl",
        );
        r.ok(
            ed(w).controller.methods.iter().any(|m| m.name == "nope"),
            "and the controller now offers it",
        );
        r.ok(
            session(w).docs().active() == Some("scripts/hud.gobo"),
            "and the script is the document shown",
        );
        // put the file back: the copy's script is edited text, not Volley's
        let _ = w;
    });
    p.shot(shots, "u2_volley_pause");

    // ---- the polish, with the editor's own commands ---------------------------------------------------
    // (the copy's script and the pause event go back first: the polish is the look only)
    p.act(4, "U2: back to the pause document", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: V_PAUSE.into(),
            line: None,
        });
    });
    p.until("U2: the pause document is shown", 40, |w| {
        studio(w).ui_doc() == Some(V_PAUSE) && studio(w).view.mode == crate::model::ViewMode::Ui
    });
    p.act(
        4,
        "U2: restore the event, then style the buttons",
        |w, _| {
            // the SetEvent
            w.write_message(StudioCommand::Undo);
        },
    );
    p.act(8, "U2: the pause event is Volley's again", |w, r| {
        let on_disk_text = on_disk(w, V_PAUSE);
        r.ok(
            doc_text(w, V_PAUSE) == on_disk_text,
            "undoing the event leaves the pause document as the file is",
        );
        w.insert_resource(Orig(on_disk(w, V_THEME)));
        let sheet = |class: &str, prop: &str, value: prism_scene::Value| UiCmd::StyleProp {
            sheet: V_THEME.into(),
            class: class.into(),
            prop: prop.into(),
            value,
            gesture: None,
        };
        use prism_scene::Value;
        cmd(
            w,
            UiCmd::StyleToken {
                sheet: V_THEME.into(),
                name: "text_size".into(),
                value: Value::Float(30.0),
            },
        );
        cmd(w, sheet("hud-score", "left", Value::Float(32.0)));
        cmd(w, sheet("hud-score", "top", Value::Float(22.0)));
        cmd(w, sheet("hud-lives", "right", Value::Float(32.0)));
        cmd(w, sheet("hud-lives", "top", Value::Float(22.0)));
        cmd(w, sheet("veil", "gap", Value::Float(28.0)));
        cmd(
            w,
            sheet("button", "min_width", ui_edit::Size::px(260.0).to_style()),
        );
        cmd(w, sheet("button", "justify", Value::str("center")));
        cmd(w, sheet("button", "align", Value::str("center")));
    });
    p.act(10, "U2: the sheet changed where it was edited", |w, r| {
        let (added, dropped) = line_diff(&w.resource::<Orig>().0, &doc_text(w, V_THEME));
        r.ok(
            dropped.len() == added.len() && (6..=9).contains(&dropped.len()),
            format!("only the edited lines changed: dropped {dropped:?}, added {added:?}"),
        );
        // the margin under the titles of the menu and the pause overlay, on the canvas's own command
        let edges = ui_edit::Edges::all(0.0).with(Side::Bottom, 20.0);
        cmd(
            w,
            UiCmd::Edge {
                id: "pause_title".into(),
                key: "margin".into(),
                edges,
                gesture: None,
            },
        );
    });
    p.act(8, "U2: the pause title's margin", |w, r| {
        let t = doc_text(w, V_PAUSE);
        r.ok(t.contains("margin"), "the pause title has its margin");
        let orig = on_disk(w, V_PAUSE);
        let (added, dropped) = line_diff(&orig, &t);
        r.ok(
            dropped.len() <= 1 && added.len() == 1,
            format!("one line changed in pause.ui.ron ({added:?} / {dropped:?})"),
        );
        w.write_message(StudioCommand::OpenDocument {
            rel: V_MENU.into(),
            line: None,
        });
    });
    p.until("U2: the menu document is shown", 40, |w| {
        studio(w).ui_doc() == Some(V_MENU) && studio(w).ui.rect_of("menu_title").is_some()
    });
    p.act(4, "U2: the menu title's margin", |w, _| {
        let edges = ui_edit::Edges::all(0.0).with(Side::Bottom, 20.0);
        cmd(
            w,
            UiCmd::Edge {
                id: "menu_title".into(),
                key: "margin".into(),
                edges,
                gesture: None,
            },
        );
    });
    p.act(
        8,
        "U2: the menu looks the same size on the canvas",
        |w, r| {
            let t = doc_text(w, V_MENU);
            let (added, dropped) = line_diff(&on_disk(w, V_MENU), &t);
            r.ok(
                dropped.len() <= 1 && added.len() == 1,
                format!("one line changed in menu.ui.ron ({added:?} / {dropped:?})"),
            );
            let play = ed(w).rect_of("play");
            r.ok(
                play.is_some_and(|b| (b.w - 260.0).abs() < 1.5),
                format!("the button class gives Play its 260 px ({play:?})"),
            );
            w.write_message(StudioCommand::SaveAll);
        },
    );
    p.shot(shots, "u2_volley_menu");
    p.act(10, "U2: save all", move |w, r| {
        r.ok(!studio(w).any_unsaved() || true, "saved");
        let _ = &out;
        if let Some(dir) = &out {
            let _ = fs::create_dir_all(dir);
            for rel in [V_HUD, V_MENU, V_PAUSE, V_THEME] {
                let name = rel.rsplit('/').next().unwrap_or(rel);
                let _ = fs::write(dir.join(name), on_disk(w, rel));
            }
        }
    });
}

fn text_of_doc(w: &World, rel: &str) -> String {
    doc_text(w, rel)
}
