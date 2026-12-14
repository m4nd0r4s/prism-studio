//! The scripted check of **I7**: the shell's layout (the bottom dock never covers a document, every
//! editor scrolls), the input editor's context tree, "Used by" for scripts and the reference index,
//! and the graph editor.
//!
//! Everything runs on a copy of Volley (`i3::open_volley`).

use bevy::ui::{OverflowAxis, ScrollPosition};
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use prism_studio_core::dock::{Dock, Node as DockNode};

use super::*;
use crate::Region;
use crate::dock::{DockCmd, DockState};

/// The editors the layout check opens: the file, and what it is.
const EDITORS: &[(&str, &str)] = &[
    ("assets/input/volley.input.ron", "input editor"),
    ("assets/ui/hud.ui.ron", "UI editor"),
    ("assets/ui/theme.style.ron", "style editor"),
    ("assets/data/ship.data.ron", "data asset editor"),
    ("assets/materials/shard.mat.ron", "material document"),
    ("assets/levels/arena.scene.ron", "scene document"),
    ("scripts/ship.gobo", "script editor"),
];

/// The window height the layout check shrinks to (logical px): small enough that every form is
/// taller than the area that is left above the bottom dock.
const SMALL_H: f32 = 520.0;

fn rect(w: &World, e: Entity) -> Rect {
    match (w.get::<ComputedNode>(e), w.get::<UiGlobalTransform>(e)) {
        (Some(c), Some(t)) => screen_rect(c, t),
        _ => Rect::new(0.0, 0.0, 0.0, 0.0),
    }
}

fn region(w: &mut World, which: Region) -> Option<Entity> {
    let mut q = w.query::<(Entity, &Region)>();
    q.iter(w).find(|(_, r)| **r == which).map(|(e, _)| e)
}

/// The bottom dock's body (the active tab), `None` when the dock does not show.
fn bottom_body(w: &World) -> Option<Entity> {
    let dock = w.resource::<DockState>();
    if !dock.layout.shows(Dock::Bottom) {
        return None;
    }
    match dock.layout.node(&Dock::Bottom.path())? {
        DockNode::Tabs { active, panels, .. } => dock.body(panels.get(*active)?),
        DockNode::Split { .. } => None,
    }
}

/// The top edge of the bottom dock's body, `None` when it does not show.
fn bottom_top(w: &World) -> Option<f32> {
    let r = rect(w, bottom_body(w)?);
    (r.height() > 1.0).then_some(r.min.y)
}

/// What the document area holds when it is walked: the scroll containers, and the content that is
/// cut off without a way to reach it.
#[derive(Default, Debug)]
struct Walk {
    scrollers: Vec<Entity>,
    /// Content past the bottom of the document area that no scroll container carries.
    cut: Vec<String>,
}

fn shown(w: &World, e: Entity) -> bool {
    w.get::<Node>(e).is_some_and(|n| n.display != Display::None)
}

fn walk(w: &World, e: Entity, doc: Rect, under_scroll: bool, out: &mut Walk) {
    if !shown(w, e) {
        return;
    }
    let node = w.get::<Node>(e).expect("a node");
    let r = rect(w, e);
    let scroller = node.overflow.y == OverflowAxis::Scroll;
    if scroller {
        out.scrollers.push(e);
    }
    if !under_scroll
        && !scroller
        && node.position_type != PositionType::Absolute
        && r.height() > 0.5
        && r.max.y > doc.max.y + 1.0
    {
        let name = w
            .get::<Name>(e)
            .map(|n| n.to_string())
            .or_else(|| w.get::<Text>(e).map(|t| format!("text {:?}", t.0)))
            .unwrap_or_else(|| format!("{e:?}"));
        out.cut.push(format!(
            "{name} ends at {:.0} (area {:.0})",
            r.max.y, doc.max.y
        ));
    }
    if let Some(kids) = w.get::<Children>(e) {
        for k in kids.iter() {
            walk(w, k, doc, under_scroll || scroller, out);
        }
    }
}

/// The last text (in tree order) under `e` that has a box on screen.
fn last_text(w: &World, e: Entity) -> Option<(Entity, Rect)> {
    if !shown(w, e) {
        return None;
    }
    if w.get::<Node>(e)
        .is_some_and(|n| n.position_type == PositionType::Absolute)
    {
        return None;
    }
    let mut best = None;
    if let Some(kids) = w.get::<Children>(e) {
        for k in kids.iter() {
            if let Some(b) = last_text(w, k) {
                best = Some(b);
            }
        }
    }
    if best.is_none() && w.get::<Text>(e).is_some() {
        let r = rect(w, e);
        if r.height() > 0.5 && r.width() > 0.5 {
            best = Some((e, r));
        }
    }
    best
}

/// The content of a scroll container is taller than the container.
fn overflows(w: &World, e: Entity) -> bool {
    w.get::<ComputedNode>(e)
        .is_some_and(|c| c.content_size().y > c.size().y + 1.0)
}

/// A small window: the Studio's root is `h` px tall (the OS window is not ours to resize).
fn small_window(w: &mut World, h: Option<f32>) {
    let mut q = w.query_filtered::<&mut Node, With<crate::StudioRoot>>();
    if let Ok(mut n) = q.single_mut(w) {
        n.height = h.map_or(Val::Auto, Val::Px);
    }
}

#[derive(Resource)]
struct Scrolled(Vec<Entity>);

/// Item 1: with the bottom dock open and the window small, each editor's last field is reachable
/// by the wheel, is not under the dock, and nothing is cut off without a scroll bar.
pub fn layout(p: &mut Prog) {
    p.act(2, "I7: a small window with the bottom dock open", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Reset));
        small_window(w, Some(SMALL_H));
    });
    p.act(
        10,
        "I7: the bottom dock shows, the side docks are closed",
        |w, _| {
            // the OS window may be narrow: the centre keeps a usable width
            for d in [Dock::Left, Dock::Right] {
                if w.resource::<DockState>().layout.shows(d) {
                    w.write_message(StudioCommand::Dock(DockCmd::Toggle(d)));
                }
            }
            if !w.resource::<DockState>().layout.shows(Dock::Bottom) {
                w.write_message(StudioCommand::Dock(DockCmd::Toggle(Dock::Bottom)));
            }
        },
    );
    p.act(12, "I7: the dock is open", |w, r| {
        let top = bottom_top(w);
        r.ok(
            top.is_some(),
            format!("the bottom dock has a body ({top:?})"),
        );
        let root = w
            .query_filtered::<Entity, With<crate::StudioRoot>>()
            .single(w)
            .ok()
            .map(|e| rect(w, e));
        r.ok(
            root.is_some_and(|r| (r.height() - SMALL_H).abs() < 30.0),
            format!("the window is small ({root:?})"),
        );
    });
    for (rel, what) in EDITORS.iter().copied() {
        p.act(2, &format!("I7: open the {what}"), move |w, _| {
            w.write_message(StudioCommand::OpenDocument {
                rel: rel.into(),
                line: None,
            });
        });
        p.until(&format!("I7: the {what} is active"), 60, move |w| {
            studio(w)
                .session()
                .is_some_and(|s| s.docs().active_doc().is_some_and(|d| d.rel() == rel))
        });
        p.act(14, &format!("I7: the {what}: the area"), move |w, r| {
            let Some(doc_e) = region(w, Region::Doc) else {
                r.ok(false, "the document region exists");
                return;
            };
            let doc = rect(w, doc_e);
            if std::env::var_os("PRISM_STUDIO_I7_DUMP").is_some() {
                let bar = region(w, Region::Bar).map(|e| rect(w, e));
                eprintln!(
                    "I7 {what}: bar {bar:?} doc {doc:?} dock top {:?}",
                    bottom_top(w)
                );
                let mut out = Walk::default();
                walk(w, doc_e, doc, false, &mut out);
                for e in &out.scrollers {
                    eprintln!(
                        "I7   scroller {e:?} {:?} overflows {}",
                        rect(w, *e),
                        overflows(w, *e)
                    );
                }
            }
            if let Some(top) = bottom_top(w) {
                r.ok(
                    doc.max.y <= top + 1.5,
                    format!(
                        "the {what}: the document area ({:.0}) ends above the dock ({top:.0})",
                        doc.max.y
                    ),
                );
            }
            let mut out = Walk::default();
            walk(w, doc_e, doc, false, &mut out);
            r.ok(
                out.cut.is_empty(),
                format!(
                    "the {what}: nothing is cut off without scrolling ({:?})",
                    out.cut.iter().take(3).collect::<Vec<_>>()
                ),
            );
            let long: Vec<Entity> = out
                .scrollers
                .iter()
                .copied()
                .filter(|e| overflows(w, *e))
                .collect();
            w.insert_resource(Scrolled(long));
        });
        // each scroll area with more than fits: the pointer over it, the wheel, then the last text
        for k in 0..3 {
            p.act(
                2,
                &format!("I7: the {what}: pointer over area {k}"),
                move |w, _| {
                    let Some(e) = w.resource::<Scrolled>().0.get(k).copied() else {
                        return;
                    };
                    let top = bottom_top(w);
                    let c = rect(w, e);
                    let bottom = top.map_or(c.max.y, |t| t.min(c.max.y));
                    super::i3::mouse_to(w, Vec2::new(c.center().x, (c.min.y + bottom) / 2.0));
                },
            );
            p.act(
                3,
                &format!("I7: the {what}: wheel over area {k}"),
                move |w, _| {
                    if w.resource::<Scrolled>().0.get(k).is_none() {
                        return;
                    }
                    let window = w
                        .query_filtered::<Entity, With<PrimaryWindow>>()
                        .single(w)
                        .unwrap_or(Entity::PLACEHOLDER);
                    let wheel = bevy::input::mouse::MouseWheel {
                        unit: bevy::input::mouse::MouseScrollUnit::Pixel,
                        x: 0.0,
                        y: -20000.0,
                        window,
                        phase: bevy::input::touch::TouchPhase::Moved,
                    };
                    w.write_message(bevy::window::WindowEvent::from(wheel));
                    w.write_message(wheel);
                },
            );
            p.act(6, &format!("I7: the {what}: area {k} at its end"), move |w, r| {
                let Some(e) = w.resource::<Scrolled>().0.get(k).copied() else {
                    return;
                };
                let top = bottom_top(w);
                let y = w.get::<ScrollPosition>(e).map_or(0.0, |s| s.y);
                r.ok(y > 0.0, format!("the {what}: the wheel scrolled area {k} ({y:.0} px)"));
                let c = rect(w, e);
                let Some((_, t)) = last_text(w, e) else {
                    return;
                };
                r.ok(
                    t.max.y <= c.max.y + 1.5
                        && t.min.y >= c.min.y - 1.5
                        && top.is_none_or(|top| t.max.y <= top + 1.5),
                    format!(
                        "the {what}: area {k}'s last text ({:.0}..{:.0}) is inside it ({:.0}..{:.0}) and above the dock ({top:?})",
                        t.min.y, t.max.y, c.min.y, c.max.y
                    ),
                );
            });
        }
    }
    p.act(2, "I7: restore the window", |w, _| small_window(w, None));
}

/// The scenario `PRISM_STUDIO_CHECK_ONLY=i7` runs on a copy of Volley.
pub fn on_volley(p: &mut Prog, _shots: &Option<PathBuf>) {
    layout(p);
}
