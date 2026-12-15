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
use crate::input_editor::model::InputCmd;
use crate::input_editor::view::{ActionRow, CtxGroup, CtxHeader};
use prism_studio_core::input_map::InputMap;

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
    match dock.layout.node(dock.layout.dock_path(Dock::Bottom))? {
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

// ---- item 2: the input editor's tree -----------------------------------------------------------

const MAP: &str = "assets/input/volley.input.ron";

fn cmd(w: &mut World, c: InputCmd) {
    w.write_message(StudioCommand::Input(c));
}

fn map(w: &World) -> InputMap {
    InputMap::read(&doc_text(w, MAP)).expect("the map reads")
}

/// The groups of the tree, in order, with the names of their rows.
fn tree_groups(w: &mut World) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(Entity, String)> = {
        let mut q = w.query::<(Entity, &CtxGroup)>();
        q.iter(w).map(|(e, g)| (e, g.ctx.clone())).collect()
    };
    // in tree order: the column's children
    groups.sort_by_key(|(e, _)| {
        let p = w.get::<ChildOf>(*e).map(ChildOf::parent);
        p.and_then(|p| w.get::<Children>(p))
            .and_then(|c| c.iter().position(|x| x == *e))
            .unwrap_or(usize::MAX)
    });
    groups
        .into_iter()
        .map(|(g, ctx)| {
            let names: Vec<String> = w
                .get::<Children>(g)
                .map(|c| {
                    c.iter()
                        .filter_map(|k| w.get::<ActionRow>(k).map(|r| r.name.clone()))
                        .collect()
                })
                .unwrap_or_default();
            (ctx, names)
        })
        .collect()
}

/// The texts of an action's row, in order: the kind, the name, the binding count.
fn row_texts(w: &mut World, row: &str) -> Vec<String> {
    let Some(e) = row_of(w, row) else {
        return vec![];
    };
    w.get::<Children>(e)
        .map(|c| {
            c.iter()
                .filter_map(|k| w.get::<Text>(k).map(|t| t.0.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn header_of(w: &mut World, ctx: &str) -> Option<Entity> {
    let mut q = w.query::<(Entity, &CtxHeader)>();
    q.iter(w).find(|(_, h)| h.ctx == ctx).map(|(e, _)| e)
}

fn row_of(w: &mut World, name: &str) -> Option<Entity> {
    let mut q = w.query::<(Entity, &ActionRow)>();
    q.iter(w).find(|(_, r)| r.name == name).map(|(e, _)| e)
}

fn pointer_over(w: &mut World, e: Entity) {
    if let Some(at) = super::i3::center_of(w, e) {
        super::i3::mouse_to(w, at);
    }
}

fn context_of(w: &World, action: &str) -> String {
    let m = map(w);
    m.actions[m.find(action).expect("the action")]
        .context
        .clone()
}

fn hits_first(w: &World) -> Vec<String> {
    use bevy::picking::hover::HoverMap;
    let hits: Vec<Entity> = w
        .resource::<HoverMap>()
        .values()
        .flat_map(|h| h.keys().copied())
        .collect();
    hits.into_iter()
        .map(|e| {
            format!(
                "{e:?} name {:?} rect {:?} text {:?} z {:?}",
                w.get::<Name>(e).map(ToString::to_string),
                rect(w, e),
                w.get::<Text>(e).map(|t| t.0.clone()),
                w.get::<GlobalZIndex>(e).map(|z| z.0)
            )
        })
        .collect()
}

/// A real drag of a row onto a context's header: press, move, move, release.
fn drag_row(p: &mut Prog, what: &'static str, action: &'static str, ctx: &'static str) {
    p.act(
        3,
        &format!("I7: {what}: the pointer on {action}"),
        move |w, _| {
            if let Some(e) = row_of(w, action) {
                pointer_over(w, e);
            }
        },
    );
    p.act(2, &format!("I7: {what}: press"), |w, _| {
        super::i3::mouse(w, ButtonState::Pressed);
    });
    p.act(2, &format!("I7: {what}: move"), move |w, _| {
        if let Some(e) = row_of(w, action)
            && let Some(at) = super::i3::center_of(w, e)
        {
            super::i3::mouse_to(w, at + Vec2::new(0.0, 14.0));
        }
    });
    p.act(2, &format!("I7: {what}: over {ctx:?}"), move |w, _| {
        if let Some(e) = header_of(w, ctx) {
            pointer_over(w, e);
        }
    });
    p.act(3, &format!("I7: {what}: release"), move |w, _| {
        if std::env::var_os("PRISM_STUDIO_I7_DUMP").is_some() {
            let hdr = header_of(w, ctx).map(|e| rect(w, e));
            {
                use bevy::picking::hover::HoverMap;
                let hits: Vec<Entity> = w
                    .resource::<HoverMap>()
                    .values()
                    .flat_map(|h| h.keys().copied())
                    .collect();
                for mut e in hits {
                    let mut chain = vec![];
                    loop {
                        chain.push(format!(
                            "{e:?}{}{}{}",
                            if w.get::<CtxGroup>(e).is_some() {
                                " GROUP"
                            } else {
                                ""
                            },
                            if w.get::<CtxHeader>(e).is_some() {
                                " HEADER"
                            } else {
                                ""
                            },
                            if w.get::<ActionRow>(e).is_some() {
                                " ROW"
                            } else {
                                ""
                            },
                        ));
                        match w.get::<ChildOf>(e) {
                            Some(p) if chain.len() < 8 => e = p.parent(),
                            _ => break,
                        }
                    }
                    eprintln!("I7   chain {}", chain.join(" < "));
                    let h = hits_first(w);
                    eprintln!("I7   hovered {h:?}");
                }
            }
            eprintln!(
                "I7 drag {what}: over {} drag {:?} header {hdr:?}",
                super::i3::hover(w),
                w.resource::<Studio>().input.drag,
            );
        }
        super::i3::mouse(w, ButtonState::Released);
    });
}

/// Item 2: the action list is a tree of contexts.
pub fn tree(p: &mut Prog) {
    p.act(
        2,
        "I7: the input map, with room: the side docks closed",
        |w, _| {
            w.write_message(StudioCommand::Dock(DockCmd::Reset));
            for d in [Dock::Left, Dock::Right] {
                if w.resource::<DockState>().layout.shows(d) {
                    w.write_message(StudioCommand::Dock(DockCmd::Toggle(d)));
                }
            }
            w.write_message(StudioCommand::OpenDocument {
                rel: MAP.into(),
                line: None,
            });
        },
    );
    p.until("I7: the input editor shows the tree", 60, |w| {
        studio(w).input_doc().as_deref() == Some(MAP) && !tree_groups(w).is_empty()
    });
    p.act(8, "I7: the tree is grouped by context", |w, r| {
        let g = tree_groups(w);
        let names: Vec<&str> = g.iter().map(|(c, _)| c.as_str()).collect();
        r.ok(
            names == ["game", "menu", ""],
            format!("the groups are game, menu and (none) ({names:?})"),
        );
        r.ok(
            g.len() == 3
                && g[0].1 == ["move", "fire", "restart", "pause"]
                && g[1].1 == ["accept", "back", "ui_up", "ui_down"]
                && g[2].1.is_empty(),
            format!("each group has its actions ({g:?})"),
        );
        let m = map(w);
        for a in &m.actions {
            let t = row_texts(w, &a.name);
            r.ok(
                t.len() == 2 && t[0] == a.kind.name() && t[1] == a.name,
                format!(
                    "{}: its row shows the kind and the name, no count ({t:?})",
                    a.name
                ),
            );
            // the bindings show as one small icon per device
            let icons = row_of(w, &a.name)
                .and_then(|row| {
                    let kids: Vec<Entity> = w.get::<Children>(row)?.iter().collect();
                    kids.into_iter().find_map(|k| {
                        let tip = w.get::<bevy_prism::inspector::widgets::kit::Tooltip>(k)?;
                        tip.title
                            .contains("binding")
                            .then(|| w.get::<Children>(k).map_or(0, |c| c.len()))
                    })
                })
                .unwrap_or(0);
            let want = crate::input_editor::form::devices_of(a).len();
            r.ok(
                icons == want,
                format!(
                    "{}: {} bindings on {want} devices show {icons} icons",
                    a.name,
                    a.bindings.len()
                ),
            );
        }
        r.ok(
            header_of(w, "").is_some(),
            "the default context is there as (none)",
        );
    });
    // ---- collapse ----------------------------------------------------------------------------
    p.act(2, "I7: close the menu context", |w, _| {
        cmd(w, InputCmd::ToggleContext("menu".into()));
    });
    p.act(6, "I7: the menu rows are gone, game's stay", |w, r| {
        let g = tree_groups(w);
        r.ok(
            g.iter()
                .find(|(c, _)| c == "menu")
                .is_some_and(|(_, n)| n.is_empty())
                && g.iter()
                    .find(|(c, _)| c == "game")
                    .is_some_and(|(_, n)| n.len() == 4),
            format!("a closed context shows no rows ({g:?})"),
        );
        r.ok(header_of(w, "menu").is_some(), "its header stays");
        cmd(w, InputCmd::ToggleContext("menu".into()));
    });
    p.act(6, "I7: open again", |w, r| {
        let g = tree_groups(w);
        r.ok(
            g.iter()
                .find(|(c, _)| c == "menu")
                .is_some_and(|(_, n)| n.len() == 4),
            "the context opens again",
        );
    });
    // ---- drag between contexts ---------------------------------------------------------------
    drag_row(p, "drag fire to menu", "fire", "menu");
    p.act(8, "I7: fire is in the menu context", |w, r| {
        r.ok(
            context_of(w, "fire") == "menu",
            "dragging an action onto a context puts it there (the file says so)",
        );
        let g = tree_groups(w);
        r.ok(
            g.iter()
                .find(|(c, _)| c == "menu")
                .is_some_and(|(_, n)| n.contains(&"fire".to_string())),
            format!("and the tree shows it under menu ({g:?})"),
        );
    });
    drag_row(p, "drag fire out", "fire", "");
    p.act(8, "I7: fire is in (none)", |w, r| {
        r.ok(
            context_of(w, "fire").is_empty(),
            "dragging onto (none) takes it out of its context",
        );
        let g = tree_groups(w);
        r.ok(
            g.iter()
                .find(|(c, _)| c.is_empty())
                .is_some_and(|(_, n)| n == &["fire".to_string()]),
            format!("under (none) ({g:?})"),
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(
        8,
        "I7: undo puts fire back in menu, undo again in game",
        |w, r| {
            r.ok(context_of(w, "fire") == "menu", "one undo per drag");
            w.write_message(StudioCommand::Undo);
        },
    );
    p.act(8, "I7: back as it was", |w, r| {
        r.ok(context_of(w, "fire") == "game", "fire is in game again");
    });
    // a click on a row is not a drag
    p.act(2, "I7: a click is not a drag", |w, _| {
        if let Some(e) = row_of(w, "back") {
            pointer_over(w, e);
        }
    });
    p.act(2, "I7: press", |w, _| {
        super::i3::mouse(w, ButtonState::Pressed)
    });
    p.act(2, "I7: release", |w, _| {
        super::i3::mouse(w, ButtonState::Released)
    });
    p.act(8, "I7: the row is selected, nothing moved", |w, r| {
        r.ok(
            studio(w).input.sel.as_deref() == Some("back") && context_of(w, "back") == "menu",
            "a click selects and does not move",
        );
    });
    // ---- add and rename a context ------------------------------------------------------------
    p.act(2, "I7: add a context", |w, _| {
        w.resource_mut::<Studio>().input.ctx_new = "cutscene".into();
        cmd(w, InputCmd::AddContextFromField);
    });
    p.act(8, "I7: the new context is a group of its own", |w, r| {
        let g = tree_groups(w);
        r.ok(
            g.iter().any(|(c, n)| c == "cutscene" && n.is_empty()),
            format!("an empty context shows ({g:?})"),
        );
        r.ok(
            g.last().is_some_and(|(c, _)| c.is_empty()),
            "and (none) stays last",
        );
        r.ok(
            !doc_text(w, MAP).contains("cutscene"),
            "an empty context is not in the file",
        );
    });
    drag_row(p, "drag pause to cutscene", "pause", "cutscene");
    p.act(8, "I7: pause is in the new context", |w, r| {
        r.ok(
            context_of(w, "pause") == "cutscene",
            "an action dragged into the new context is in the file",
        );
    });
    p.act(2, "I7: rename the cutscene context", |w, _| {
        cmd(w, InputCmd::RenameContextStart(Some("cutscene".into())));
    });
    p.act(6, "I7: the header is a field", |w, r| {
        r.ok(
            studio(w).input.ctx_rename.as_deref() == Some("cutscene"),
            "the rename field is open",
        );
        w.resource_mut::<Studio>().input.ctx_rename_text = "story".into();
        cmd(w, InputCmd::RenameContextFromField);
    });
    p.act(8, "I7: renamed", |w, r| {
        r.ok(
            context_of(w, "pause") == "story",
            "renaming moves every action of the context",
        );
        r.ok(
            tree_groups(w)
                .iter()
                .any(|(c, n)| c == "story" && n == &["pause".to_string()]),
            "the tree shows it under the new name",
        );
        cmd(
            w,
            InputCmd::RenameContext {
                from: "menu".into(),
                to: "ui".into(),
            },
        );
    });
    p.act(8, "I7: rename the menu context: all four", |w, r| {
        let ui = map(w).actions.iter().filter(|a| a.context == "ui").count();
        r.ok(ui == 4, format!("the four menu actions are in ui ({ui})"));
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "I7: one undo takes the whole rename back", |w, r| {
        let m = map(w);
        r.ok(
            m.actions.iter().filter(|a| a.context == "menu").count() == 4
                && m.actions.iter().all(|a| a.context != "ui"),
            "a rename is one undo step",
        );
        // a name that is taken is refused
        cmd(
            w,
            InputCmd::RenameContext {
                from: "menu".into(),
                to: "game".into(),
            },
        );
    });
    p.act(8, "I7: no merging", |w, r| {
        r.ok(
            map(w)
                .actions
                .iter()
                .filter(|a| a.context == "menu")
                .count()
                == 4,
            "renaming onto another context is refused",
        );
        // pause goes back to game
        cmd(
            w,
            InputCmd::SetContext {
                action: "pause".into(),
                context: "game".into(),
            },
        );
    });
    p.act(8, "I7: the search hides a group with no match", |w, _| {
        w.resource_mut::<Studio>().input.search = "accept".into();
    });
    p.act(6, "I7: only menu is left", |w, r| {
        let mut q = w.query::<(&CtxGroup, &Node)>();
        let shown: Vec<String> = q
            .iter(w)
            .filter(|(_, n)| n.display != Display::None)
            .map(|(g, _)| g.ctx.clone())
            .collect();
        r.ok(shown == ["menu"], format!("one group matches ({shown:?})"));
        w.resource_mut::<Studio>().input.search = String::new();
    });
    p.act(4, "I7: the map is as it was", |w, r| {
        r.ok(
            context_of(w, "pause") == "game" && context_of(w, "fire") == "game",
            "the map's contexts are Volley's again",
        );
    });
}

/// The scenario `PRISM_STUDIO_CHECK_ONLY=i7` runs on a copy of Volley.
pub fn on_volley(p: &mut Prog, _shots: &Option<PathBuf>) {
    tree(p);
    used(p);
    layout(p);
}

// ---- "Used by" and the reference index ------------------------------------------------------------

/// The Properties regions (asset Details, or a script's page).
fn props_regions(w: &mut World) -> Vec<Entity> {
    w.query::<(Entity, &crate::scene_ui::HRegion)>()
        .iter(w)
        .filter(|(_, r)| **r == crate::scene_ui::HRegion::Details)
        .map(|(e, _)| e)
        .collect()
}

/// Every text of the Properties region.
fn props_texts(w: &mut World) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = props_regions(w);
    while let Some(n) = stack.pop() {
        if let Some(t) = w.get::<Text>(n) {
            out.push(t.0.clone());
        }
        if let Some(c) = w.get::<Children>(n) {
            stack.extend(c.iter());
        }
    }
    out
}

/// The text entity of Properties that reads `text`.
fn props_text_entity(w: &mut World, text: &str) -> Option<Entity> {
    let mut stack = props_regions(w);
    while let Some(n) = stack.pop() {
        if w.get::<Text>(n).is_some_and(|t| t.0 == text) {
            return Some(n);
        }
        if let Some(c) = w.get::<Children>(n) {
            stack.extend(c.iter());
        }
    }
    None
}

fn has(w: &mut World, text: &str) -> bool {
    props_texts(w).iter().any(|t| t == text)
}

fn reveal(w: &mut World, path: &str) {
    w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::Reveal(
        path.into(),
    )));
}

const SAFE: &str = "Nothing uses it: safe to delete.";
const SHIP_ROW: &str = "Ship \u{b7} Ship";

pub fn used(p: &mut Prog) {
    p.act(2, "I7: the Properties dock shows", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Reset));
        small_window(w, None);
    });
    // the input map: the scripts use its actions
    p.act(4, "I7: select the input map", |w, _| {
        reveal(w, "input/volley.input.ron");
    });
    p.until("I7: Properties lists what uses the input map", 80, |w| {
        has(w, "Used by")
    });
    p.act(2, "I7: the input map is used by the scripts", |w, r| {
        let t = props_texts(w);
        for s in ["scripts/game.gobo", "scripts/ship.gobo"] {
            r.ok(
                t.iter().any(|x| x == s),
                format!("the input map is used by {s}: {t:?}"),
            );
        }
        r.ok(
            !t.iter().any(|x| x == SAFE),
            "the input map is never safe to delete",
        );
    });
    // a HUD script: it controls UI nodes
    p.act(2, "I7: select the HUD script", |w, _| {
        reveal(w, "scripts/hud.gobo");
    });
    p.until("I7: the HUD script's Properties", 80, |w| {
        has(w, "Attached to")
    });
    p.act(
        2,
        "I7: the HUD script uses its UI and the input map",
        |w, r| {
            let t = props_texts(w);
            r.ok(
                t.iter().any(|x| x == "ui/hud.ui.ron"),
                format!("the HUD script uses ui/hud.ui.ron (controllers): {t:?}"),
            );
            r.ok(
                t.iter().any(|x| x == "input/volley.input.ron"),
                "the HUD script uses the input map (its actions)",
            );
        },
    );
    // a script that a prefab attaches: ship.gobo
    p.act(2, "I7: open the ship script", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "scripts/ship.gobo".into(),
            line: None,
        });
    });
    p.until(
        "I7: Properties lists the entities that attach it",
        80,
        |w| has(w, "Attached to") && has(w, SHIP_ROW),
    );
    p.act(2, "I7: the scene's name and the entity's name", |w, r| {
        let t = props_texts(w);
        r.ok(
            t.iter().any(|x| x == SHIP_ROW),
            format!("the prefab Ship attaches it on its entity Ship: {t:?}"),
        );
        r.ok(
            !t.iter().any(|x| x == SAFE),
            "an attached script is not safe to delete",
        );
    });
    p.act(3, "I7: click the row: the pointer on it", |w, _| {
        if let Some(e) = props_text_entity(w, SHIP_ROW)
            && let Some(at) = super::i3::center_of(w, e)
        {
            super::i3::mouse_to(w, at);
        }
    });
    p.act(2, "I7: press", |w, _| {
        super::i3::mouse(w, ButtonState::Pressed);
    });
    p.act(2, "I7: release", |w, _| {
        super::i3::mouse(w, ButtonState::Released);
    });
    p.until("I7: the prefab opens with the entity selected", 80, |w| {
        let s = studio(w);
        s.scene.current.as_deref() == Some("assets/prefabs/ship.prefab.ron")
            && s.scene.selection == ["ship".to_string()]
    });
    // a scene uses what its reference fields name, and the script of its behaviours
    p.act(2, "I7: select the prefab", |w, _| {
        reveal(w, "prefabs/ship.prefab.ron");
    });
    p.until("I7: the prefab's Properties", 80, |w| has(w, "Uses"));
    p.act(
        2,
        "I7: the prefab uses its bullet and its script",
        |w, r| {
            let t = props_texts(w);
            r.ok(
                t.iter().any(|x| x == "prefabs/bullet_player.prefab.ron"),
                format!("a reference field is a use: {t:?}"),
            );
            r.ok(
                t.iter().any(|x| x == "scripts/ship.gobo"),
                "a behaviour is a use of its script",
            );
        },
    );
    // an asset nothing uses
    p.act(2, "I7: an unused input map", |w, _| {
        let root = studio(w)
            .session()
            .map(|x| x.project().root().to_path_buf());
        if let Some(root) = root {
            let _ = std::fs::write(root.join("assets/input/unused.input.ron"), "(actions: [])");
        }
    });
    p.until("I7: the library has it", 200, |w| {
        studio(w)
            .session()
            .and_then(|x| x.with_library(|l| l.get("input/unused.input.ron").is_some()))
            .unwrap_or(false)
    });
    p.act(2, "I7: select it", |w, _| {
        reveal(w, "input/unused.input.ron");
    });
    p.until("I7: it shows a verdict", 80, |w| {
        props_texts(w)
            .iter()
            .any(|t| t == SAFE || t.starts_with("Nothing found that uses it"))
    });
    p.act(2, "I7: the verdict is honest", |w, r| {
        let t = props_texts(w);
        let gaps = studio(w)
            .session()
            .and_then(|s| {
                s.with_library(|l| prism_studio_core::links::index_gaps(l.index(), s.registry()))
            })
            .unwrap_or_default();
        let safe = t.iter().any(|x| x == SAFE);
        r.ok(
            safe == gaps.is_empty(),
            format!("safe to delete only when the scan is complete (safe {safe}, gaps {gaps:?})"),
        );
    });
}
