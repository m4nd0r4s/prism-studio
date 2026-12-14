//! The checks of item I9/8, the polished input editor: the header's controls, the "Add binding"
//! popover (Listen area, grid, search), the binding cards (reorder, the one that fires lights up),
//! the live panel's visuals, the tree's device icons, and **no two texts overlapping at three
//! widths** (wide, medium, narrow) with the popover open and closed.
//!
//! A child of `input`: it uses that file's helpers (`cmd`, `map`, `action`, `undo`, `chord`).

use super::*;
use crate::input_editor::form::{
    BindingCard, ContextCtl, InputLayout, KindCtl, Part, PickerGroup, PickerItem,
};
use crate::input_editor::model::{InputCmd, Listen};
use crate::input_editor::view::{ActionRow, Live};
use bevy_prism::inspector::theme::{PrismTheme, token};
use prism_studio_core::input_map::{Binding, Kind};

/// How many edits the document had when a step began.
#[derive(Resource)]
struct Mark(usize);

/// How many bindings `move` had when the check began.
#[derive(Resource)]
struct Base(usize);

fn action_button(w: &mut World, c: InputCmd) -> Option<Entity> {
    let want = StudioCommand::Input(c);
    let mut q = w.query::<(Entity, &crate::ui::StudioButton)>();
    q.iter(w).find(|(_, b)| b.0 == want).map(|(e, _)| e)
}

fn activate(w: &mut World, e: Entity) {
    w.trigger(bevy::ui_widgets::Activate { entity: e });
}

fn enum_change(w: &mut World, e: Entity, value: usize) {
    w.trigger(bevy::ui_widgets::ValueChange {
        source: e,
        value,
        is_final: true,
    });
}

fn visible_items(w: &mut World) -> Vec<String> {
    let mut q = w.query::<(&PickerItem, &Node)>();
    q.iter(w)
        .filter(|(_, n)| n.display != Display::None)
        .map(|(i, _)| i.hay.clone())
        .collect()
}

fn card_count(w: &mut World) -> usize {
    w.query::<&BindingCard>().iter(w).count()
}

/// The box of a UI node, in physical pixels.
fn boxed(w: &World, e: Entity) -> Option<Rect> {
    let t = w.get::<UiGlobalTransform>(e)?.translation;
    let s = w.get::<ComputedNode>(e)?.size();
    Some(Rect::from_center_size(t, s))
}

/// What of `e`'s box a scroll area or clip inside the tab lets through (`None`: nothing shows).
fn visible_box(w: &World, e: Entity, host: Entity) -> Option<Rect> {
    let mut r = boxed(w, e)?;
    let mut at = w.get::<ChildOf>(e).map(|c| c.parent());
    while let Some(x) = at {
        // the dock around the tab clips it too, but the tab is laid out whole: stop at its root
        if x == host {
            break;
        }
        // the form and the live panel scroll as a whole: what is below the fold is laid out in
        // order, so it is measured too; the action list clips rows that would reach into them
        let flows = w
            .get::<Part>(x)
            .is_some_and(|p| matches!(p, Part::Right | Part::Editor | Part::Live));
        if !flows
            && let Some(n) = w.get::<Node>(x)
            && (n.overflow.x != OverflowAxis::Visible || n.overflow.y != OverflowAxis::Visible)
            && let Some(b) = boxed(w, x)
        {
            r = r.intersect(b);
            if r.is_empty() {
                return None;
            }
        }
        at = w.get::<ChildOf>(x).map(|c| c.parent());
    }
    Some(r)
}

/// Is `e` or an ancestor laid out as `Display::None`?
fn hidden(w: &World, e: Entity) -> bool {
    let mut at = Some(e);
    while let Some(x) = at {
        if w.get::<Node>(x).is_some_and(|n| n.display == Display::None) {
            return true;
        }
        at = w.get::<ChildOf>(x).map(|c| c.parent());
    }
    false
}

fn under(w: &World, e: Entity, root: Entity) -> bool {
    let mut at = Some(e);
    while let Some(x) = at {
        if x == root {
            return true;
        }
        at = w.get::<ChildOf>(x).map(|c| c.parent());
    }
    false
}

fn part_box(w: &mut World, part: Part) -> Option<Rect> {
    let mut q = w.query::<(Entity, &Part)>();
    let e = q.iter(w).find(|(_, p)| **p == part).map(|(e, _)| e)?;
    boxed(w, e)
}

/// Every text of the editor that is on screen, with its box: two texts overlap when their boxes
/// share more than a few pixels; a text sticks out when it ends past the tab's right edge.
fn text_problems(w: &mut World) -> (usize, Vec<String>) {
    let Some(host) = ({
        let mut q = w.query::<(Entity, &Part)>();
        q.iter(w).find(|(_, p)| **p == Part::Host).map(|(e, _)| e)
    }) else {
        return (0, vec!["no editor".into()]);
    };
    let hostbox = boxed(w, host).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    let mut texts: Vec<(String, Rect)> = Vec::new();
    let mut q = w.query::<(Entity, &Text, &ComputedNode)>();
    let all: Vec<(Entity, String)> = q
        .iter(w)
        .filter(|(_, t, c)| !t.0.is_empty() && c.size().x > 0.0)
        .map(|(e, t, _)| (e, t.0.clone()))
        .collect();
    for (e, t) in all {
        if under(w, e, host)
            && !hidden(w, e)
            && let Some(b) = visible_box(w, e, host)
        {
            texts.push((t, b));
        }
    }
    let mut bad = Vec::new();
    for (i, (a, ra)) in texts.iter().enumerate() {
        for (b, rb) in &texts[i + 1..] {
            let x = ra.intersect(*rb);
            if x.width() > 2.0 && x.height() > 2.0 {
                bad.push(format!("`{a}` overlaps `{b}`"));
            }
        }
        // past the right edge of the tab (a column scrolls down, never sideways)
        if ra.max.x > hostbox.max.x + 1.5 {
            bad.push(format!(
                "`{a}` ends past the tab ({:.0} > {:.0})",
                ra.max.x, hostbox.max.x
            ));
        }
    }
    (texts.len(), bad)
}

/// A label that lives as long as the check does.
fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn raised(w: &World) -> Color {
    w.resource::<PrismTheme>().color(token::SURFACE_RAISED)
}

pub(super) fn polish(p: &mut Prog, shots: &Option<PathBuf>) {
    // ---- the header: kind and context are controls, not a wall of chips --------------------------
    p.act(2, "I9/8: the move action", |w, _| {
        cmd(w, InputCmd::Select(Some("move".into())));
    });
    p.act(6, "I9/8: the header card", |w, r| {
        // what earlier steps left of `move`
        let base = action(&map(w), "move").bindings.len();
        w.insert_resource(Base(base));
        let kind = {
            let mut q = w.query::<(Entity, &KindCtl)>();
            q.iter(w).map(|(e, k)| (e, k.0.clone())).collect::<Vec<_>>()
        };
        r.ok(
            kind.len() == 1 && kind[0].1 == "move",
            "the kind is one segmented control of the selected action",
        );
        let ctx = {
            let mut q = w.query::<(Entity, &ContextCtl)>();
            q.iter(w).map(|(e, c)| (e, c.clone())).collect::<Vec<_>>()
        };
        r.ok(
            ctx.len() == 1 && ctx[0].1.options == ["", "game", "menu"],
            "the context is one control with none, game and menu",
        );
        r.ok(
            action_button(w, InputCmd::AddOpen(true)).is_some(),
            "the bindings have one + Add binding button",
        );
        let groups = w.query::<&PickerGroup>().iter(w).count();
        r.ok(
            groups == 0,
            "the picker is not there until Add binding is pressed (no chip wall)",
        );
        let n = card_count(w);
        r.ok(
            n == base,
            format!("move has a card per binding ({n} cards for {base} bindings)"),
        );
        // the context control moves the action
        enum_change(w, ctx[0].0, 2);
    });
    p.act(6, "I9/8: the context control", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "move").context == "menu",
            "choosing menu in the context control puts the action there",
        );
        undo(w);
    });
    p.act(6, "I9/8: undo", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "move").context == "game",
            "one undo puts it back",
        );
        let kind = {
            let mut q = w.query::<(Entity, &KindCtl)>();
            q.iter(w).next().map(|(e, _)| e)
        };
        enum_change(w, kind.expect("the kind control"), 0);
    });
    p.act(6, "I9/8: the kind control", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "move").kind == Kind::Button,
            "choosing Button in the kind control sets the kind",
        );
        undo(w);
    });

    // ---- the popover ------------------------------------------------------------------------------
    p.act(6, "I9/8: undo, then + Add binding", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "move").kind == Kind::Axis
                && action(&m, "move").bindings.len() == w.resource::<Base>().0,
            "undo gives the axis and its bindings back",
        );
        let b = action_button(w, InputCmd::AddOpen(true)).expect("the add button");
        activate(w, b);
    });
    p.act(8, "I9/8: the popover is open", |w, r| {
        let groups = w.query::<&PickerGroup>().iter(w).count();
        r.ok(
            groups == 5,
            format!(
                "the picker has Keyboard, Mouse, Gamepad buttons, Gamepad axes and Composite ({groups} groups)"
            ),
        );
        let listen = {
            let mut q = w.query::<&crate::ui::Clickable>();
            q.iter(w).any(|c| {
                matches!(
                    &c.command,
                    StudioCommand::Input(InputCmd::Listen(Some(l))) if l.slot.is_none()
                )
            })
        };
        r.ok(listen, "a big Listen area is at the top of it");
        // the grid of the mouse buttons: three columns, rows one under the other
        let mut boxes: Vec<(String, Rect)> = Vec::new();
        let mut q = w.query::<(Entity, &PickerItem)>();
        let items: Vec<(Entity, String)> = q.iter(w).map(|(e, i)| (e, i.hay.clone())).collect();
        for (e, hay) in items {
            if hay.ends_with("mouse")
                && let Some(b) = boxed(w, e)
            {
                boxes.push((hay, b));
            }
        }
        // in reading order
        boxes.sort_by(|a, b| {
            (a.1.min.y.round(), a.1.min.x)
                .partial_cmp(&(b.1.min.y.round(), b.1.min.x))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let rows_equal = boxes.len() == 5
            && (boxes[0].1.min.y - boxes[1].1.min.y).abs() < 1.0
            && (boxes[1].1.min.y - boxes[2].1.min.y).abs() < 1.0;
        r.ok(
            rows_equal,
            format!("the mouse buttons are in a grid ({} items)", boxes.len()),
        );
        r.ok(
            boxes.len() == 5
                && boxes[0].1.max.x <= boxes[1].1.min.x + 0.5
                && boxes[1].1.max.x <= boxes[2].1.min.x + 0.5
                && boxes[3].1.min.y > boxes[0].1.max.y - 0.5,
            "cells do not overlap: three to a row, then the next row",
        );
        r.ok(
            visible_items(w).len() > 25,
            "all the inputs are listed before a search",
        );
        w.resource_mut::<Studio>().input.add_search = "trigger".into();
    });
    p.act(6, "I9/8: search", |w, r| {
        let v = visible_items(w);
        r.ok(
            v.len() == 4 && v.iter().all(|h| h.contains("trigger")),
            format!("the search narrows the picker to the four triggers ({v:?})"),
        );
        let mut q = w.query::<(&PickerGroup, &Node)>();
        let shown = q
            .iter(w)
            .filter(|(_, n)| n.display != Display::None)
            .count();
        r.ok(
            shown == 1,
            format!("and hides the groups with no match ({shown} shown)"),
        );
        w.resource_mut::<Studio>().input.add_search.clear();
        let b = action_button(
            w,
            InputCmd::AddBinding {
                action: "move".into(),
                binding: Binding::Pad("LeftTrigger".into()),
            },
        );
        r.ok(
            b.is_some(),
            "the Left Trigger item is a button of the picker",
        );
        if let Some(b) = b {
            activate(w, b);
        }
    });
    p.act(8, "I9/8: an item of the picker binds", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "move")
                .bindings
                .contains(&Binding::Pad("LeftTrigger".into())),
            "pressing an item binds it",
        );
        let groups = w.query::<&PickerGroup>().iter(w).count();
        r.ok(groups == 0, "and the popover closes");
        let n = card_count(w);
        let base = w.resource::<Base>().0;
        r.ok(
            n == base + 1,
            format!("the new binding is one more card ({n})"),
        );
        undo(w);
    });
    p.act(8, "I9/8: listen in the popover", |w, r| {
        let base = w.resource::<Base>().0;
        r.ok(card_count(w) == base, "undo took the Left Trigger off");
        let b = action_button(w, InputCmd::AddOpen(true)).expect("add");
        activate(w, b);
    });
    p.act(8, "I9/8: the Listen area", |w, _| {
        cmd(
            w,
            InputCmd::Listen(Some(Listen {
                action: "move".into(),
                slot: None,
            })),
        );
    });
    p.act(4, "I9/8: press J", |w, _| {
        chord(w, &[], KeyCode::KeyJ, true);
    });
    p.act(4, "I9/8: a key is let go", |w, _| {
        chord(w, &[], KeyCode::KeyJ, false);
    });
    p.act(8, "I9/8: listening bound J", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "move")
                .bindings
                .contains(&Binding::Key("J".into())),
            "Listen binds the key that was pressed",
        );
        r.ok(
            !w.resource::<Studio>().input.add_open,
            "and closes the popover",
        );
        let n = applied(w, MAP);
        w.insert_resource(Mark(n));
        // reorder: the new binding to the front
        cmd(
            w,
            InputCmd::MoveBinding {
                action: "move".into(),
                from: w.resource::<Base>().0,
                to: 0,
            },
        );
    });
    p.act(8, "I9/8: reordered", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "move").bindings.first() == Some(&Binding::Key("J".into())),
            "MoveBinding puts a binding first",
        );
        let n = w.resource::<Mark>().0;
        r.ok(applied(w, MAP) == n + 1, "a reorder is one undo step");
        // the drag state paints the card it is over
        let mut s = w.resource_mut::<Studio>();
        s.bypass_change_detection().input.bdrag = Some(0);
        s.bypass_change_detection().input.bdrop = Some(2);
    });
    p.act(4, "I9/8: the drop target is marked", |w, r| {
        let accent = w.resource::<PrismTheme>().color(token::ACCENT_TOOLS);
        let marked = {
            let mut q = w.query::<(&BindingCard, &BorderColor)>();
            q.iter(w)
                .filter(|(_, b)| b.top == accent)
                .map(|(c, _)| c.index)
                .collect::<Vec<_>>()
        };
        r.ok(
            marked == [2],
            format!("the card under a dragged binding is outlined ({marked:?})"),
        );
        let mut s = w.resource_mut::<Studio>();
        s.bypass_change_detection().input.bdrag = None;
        s.bypass_change_detection().input.bdrop = None;
        undo(w);
        undo(w);
    });

    // ---- the live panel and the firing card ---------------------------------------------------------
    p.act(8, "I9/8: a vec2 for the live panel", |w, r| {
        let m = map(w);
        r.ok(
            !action(&m, "move")
                .bindings
                .contains(&Binding::Key("J".into())),
            "undo took the key and the reorder off",
        );
        cmd(
            w,
            InputCmd::Add {
                name: "look".into(),
                kind: Kind::Vec2,
            },
        );
    });
    p.act(4, "I9/8: look", |w, _| {
        cmd(
            w,
            InputCmd::AddBinding {
                action: "look".into(),
                binding: Binding::Keys {
                    up: vec!["W".into()],
                    down: vec!["S".into()],
                    left: vec!["A".into()],
                    right: vec!["D".into()],
                },
            },
        );
        cmd(w, InputCmd::Select(Some("look".into())));
    });
    p.act(8, "I9/8: press W", |w, r| {
        let ring = {
            let mut q = w.query::<&Live>();
            q.iter(w)
                .any(|l| matches!(l, Live::Stick(n) if n == "look"))
        };
        r.ok(ring, "a vec2 has a dot in a ring in the live panel");
        chord(w, &[], KeyCode::KeyW, true);
    });
    p.act(6, "I9/8: the dot moved, the card lit", |w, r| {
        let top = {
            let mut q = w.query::<(&Live, &Node)>();
            q.iter(w).find_map(|(l, n)| match l {
                Live::Stick(name) if name == "look" => Some(n.top),
                _ => None,
            })
        };
        r.ok(
            matches!(top, Some(Val::Percent(t)) if t < 20.0),
            format!("W pushes the dot up in the ring ({top:?})"),
        );
        let rc = raised(w);
        let lit = {
            let mut q = w.query::<(&BindingCard, &BackgroundColor)>();
            q.iter(w)
                .filter(|(c, _)| c.action == "look")
                .map(|(_, b)| b.0 != rc)
                .collect::<Vec<_>>()
        };
        r.ok(
            lit == [true],
            format!("the card of the binding that fires is lit ({lit:?})"),
        );
        chord(w, &[], KeyCode::KeyW, false);
    });
    p.act(6, "I9/8: let go", |w, r| {
        let rc = raised(w);
        let lit = {
            let mut q = w.query::<(&BindingCard, &BackgroundColor)>();
            q.iter(w).filter(|(_, b)| b.0 != rc).count()
        };
        r.ok(lit == 0, "no card is lit once the key is up");
        cmd(w, InputCmd::Select(Some("move".into())));
        chord(w, &[], KeyCode::KeyD, true);
    });
    p.act(8, "I9/8: the axis bar", |w, r| {
        let fill = {
            let mut q = w.query::<(&Live, &Node)>();
            q.iter(w).find_map(|(l, n)| match l {
                Live::Fill(name) if name == "move" => Some((n.left, n.width)),
                _ => None,
            })
        };
        r.ok(
            matches!(fill, Some((Val::Percent(l), Val::Percent(wd))) if (l.abs() < 0.1 || (l - 50.0).abs() < 0.1) && wd > 49.0),
            format!("an axis at full push fills one half of its bar ({fill:?})"),
        );
        chord(w, &[], KeyCode::KeyD, false);
    });
    p.act(6, "I9/8: the buttons are pills", |w, r| {
        let pill = {
            let mut q = w.query::<(&Live, &Node)>();
            q.iter(w).find_map(|(l, n)| match l {
                Live::Dot(name) if name == "fire" => Some(n.height),
                _ => None,
            })
        };
        r.ok(
            pill == Some(Val::Px(22.0)),
            format!("a button's lamp is a pill that carries its state ({pill:?})"),
        );
    });

    // ---- the tree ----------------------------------------------------------------------------------------
    p.act(4, "I9/8: the tree", |w, r| {
        let rows: Vec<(Entity, String)> = {
            let mut q = w.query::<(Entity, &ActionRow)>();
            q.iter(w).map(|(e, a)| (e, a.name.clone())).collect()
        };
        let mut clutter = Vec::new();
        for (e, name) in rows {
            let kids: Vec<Entity> = w
                .get::<Children>(e)
                .map(|c| c.iter().collect())
                .unwrap_or_default();
            for k in kids {
                if w.get::<Text>(k).is_some_and(|t| t.0.starts_with('\u{d7}')) {
                    clutter.push(name.clone());
                }
            }
        }
        r.ok(
            clutter.is_empty(),
            format!("no ×N count in the tree ({clutter:?})"),
        );
    });

    // ---- nothing overlaps, at three widths, with the popover open and closed ----------------------------------
    p.act(8, "I9/8: focus mode gives the tab the window", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::FocusMode));
    });
    for (width, layout) in [
        (1200.0_f32, InputLayout::Wide),
        (700.0, InputLayout::Medium),
        (420.0, InputLayout::Narrow),
    ] {
        let name: &'static str = match layout {
            InputLayout::Wide => "wide",
            InputLayout::Medium => "medium",
            InputLayout::Narrow => "narrow",
        };
        p.act(
            4,
            leak(format!(
                "I9/8: {name} ({width} px): a chord binding and the popover open"
            )),
            move |w, _| {
                w.resource_mut::<Studio>().input.width_cap = Some(width);
                cmd(w, InputCmd::Select(Some("move".into())));
                cmd(
                    w,
                    InputCmd::AddBinding {
                        action: "move".into(),
                        binding: Binding::Chord {
                            mods: vec!["Shift".into(), "Ctrl".into()],
                            key: "J".into(),
                        },
                    },
                );
                cmd(w, InputCmd::AddOpen(true));
            },
        );
        p.act(12, leak(format!("I9/8: {name}: measured")), move |w, r| {
            let l = *w.resource::<InputLayout>();
            r.ok(
                l == layout,
                format!("{width} px lays the tab out as {layout:?} ({l:?})"),
            );
            let (n, bad) = text_problems(w);
            r.ok(n > 40, format!("{n} texts are on screen at {width} px"));
            r.ok(
                bad.is_empty(),
                format!("no two texts overlap and none leaves the tab at {width} px ({bad:?})"),
            );
            let editor = part_box(w, Part::Editor);
            let live = part_box(w, Part::Live);
            if let (Some(e), Some(l)) = (editor, live) {
                if layout == InputLayout::Wide {
                    r.ok(
                        l.min.x >= e.max.x - 1.0,
                        "wide: the live panel is to the right of the form",
                    );
                } else {
                    r.ok(
                        l.min.y >= e.max.y - 1.0,
                        format!(
                            "{name}: the live panel is under the form ({:.0} >= {:.0})",
                            l.min.y, e.max.y
                        ),
                    );
                }
            } else {
                r.ok(false, "the form and the live panel have boxes");
            }
        });
        p.shot(
            shots,
            match layout {
                InputLayout::Wide => "i9_input_wide",
                InputLayout::Medium => "i9_input_medium",
                InputLayout::Narrow => "i9_input_narrow",
            },
        );
        p.act(
            4,
            leak(format!("I9/8: {name}: the popover closed, a vec2 selected")),
            move |w, _| {
                cmd(w, InputCmd::AddOpen(false));
                cmd(w, InputCmd::Select(Some("look".into())));
            },
        );
        p.act(
            12,
            leak(format!("I9/8: {name}: measured again")),
            move |w, r| {
                let (n, bad) = text_problems(w);
                r.ok(n > 20, format!("{n} texts on screen"));
                r.ok(
                    bad.is_empty(),
                    format!("no overlap with the live circle either at {width} px ({bad:?})"),
                );
                undo(w);
            },
        );
    }
    p.act(6, "I9/8: the width is the window's again", |w, r| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::FocusMode));
        w.resource_mut::<Studio>().input.width_cap = None;
        let m = map(w);
        r.ok(
            !action(&m, "move")
                .bindings
                .iter()
                .any(|b| matches!(b, Binding::Chord { .. })),
            "the chord of the width checks is undone",
        );
    });
}
