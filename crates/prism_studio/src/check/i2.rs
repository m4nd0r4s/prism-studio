//! The scripted check of **integration round 2 (I2)**: Properties, Prism's tools as dock tabs,
//! the Add Component dialog, the Game view's size, the debugger, and components from code.

use prism_studio_core::dock::{Dock, Layout};

use super::*;
use crate::dock::{DockCmd, DockState};

/// Every registered Prism page, through its Window ▸ Prism entry and its palette command: a tab
/// in the right dock (the bottom one for logs and timelines), mounted, closable, saved per project.
pub fn tools(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    p.act(
        3,
        "I2: every Prism page has a Window > Prism entry and a palette command",
        |w, r| {
            let live = crate::pages::prism_tools(w.resource::<PageRegistry>());
            r.ok(
                live.len() >= 9,
                format!("the shell registers Prism's pages ({})", live.len()),
            );
            let menus = crate::menu::tree(&[]);
            let entries = crate::menu::entries(&menus);
            for t in &live {
                let in_menu = entries.iter().any(|e| {
                    matches!(&e.cmd, StudioCommand::Dock(DockCmd::Open(id)) if *id == t.id)
                        && e.id.starts_with("window.prism.")
                });
                r.ok(
                    in_menu,
                    format!("Window > Prism lists {} ({})", t.title, t.id),
                );
                let palette = format!("prism.open.{}", t.title.to_lowercase());
                let title = w
                    .resource::<bevy_prism::inspector::shell::commands::CommandRegistry>()
                    .get(&palette)
                    .map(|c| c.title.clone());
                r.ok(
                    title.as_deref() == Some(format!("Open {}", t.title).as_str()),
                    format!("the palette has `Open {}` ({title:?})", t.title),
                );
            }
        },
    );
    // Each tool, by the menu entry's command, one after the other.
    let tools: Vec<String> = crate::pages::builtin_tools()
        .into_iter()
        .map(|t| t.id)
        .collect();
    for id in tools {
        let first = id == "prism.Materials";
        let a = id.clone();
        p.act(2, "open the tool as the menu does", move |w, _| {
            w.write_message(StudioCommand::Dock(DockCmd::Open(a.clone())));
        });
        let b = id.clone();
        p.until("the tool is mounted", 60, move |w| {
            let d = w.resource::<DockState>();
            d.mounted.as_deref() == Some(b.as_str())
                && d.body(&b).is_some_and(|e| w.get::<Children>(e).is_some())
        });
        if first {
            p.shot(shots, "i2_tool_materials");
        }
        let c = id.clone();
        p.act(2, "the tool's tab", move |w, r| {
            let d = w.resource::<DockState>();
            let path = d.layout.find(&c);
            let dock = path.as_deref().and_then(Layout::dock_of);
            let want = if prism_studio_core::dock::tool_is_bottom(&c) {
                Dock::Bottom
            } else {
                Dock::Right
            };
            r.ok(
                dock == Some(want),
                format!("{c} docks as a tab in the {want:?} dock (got {dock:?})"),
            );
            r.ok(d.shown(&c), format!("{c} is the shown tab of its group"));
            r.ok(
                path.as_deref()
                    .and_then(|p| d.layout.node(p))
                    .is_some_and(|n| match n {
                        prism_studio_core::dock::Node::Tabs { panels, .. } => panels
                            .iter()
                            .any(|x| x == "studio.properties" || x == "studio.console"),
                        _ => false,
                    }),
                format!("{c} sits next to Properties (or the Console)"),
            );
        });
    }
    {
        let root = root.to_path_buf();
        p.until("the project's session lists the tools", 120, move |_| {
            fs::read_to_string(root.join(".prism/session.ron"))
                .is_ok_and(|s| s.contains("prism.Materials") && s.contains("prism.Errors"))
        });
    }
    p.act(2, "close one tool, reopen it", |w, r| {
        w.write_message(StudioCommand::Dock(DockCmd::Close(
            "prism.Materials".into(),
        )));
        r.ok(true, "close prism.Materials");
    });
    p.act(4, "closed", |w, r| {
        let d = w.resource::<DockState>();
        r.ok(
            d.layout.find("prism.Materials").is_none(),
            "a closed tool leaves the dock",
        );
        w.write_message(StudioCommand::Dock(DockCmd::Open("prism.Materials".into())));
    });
    p.until("reopened", 60, |w| {
        let d = w.resource::<DockState>();
        d.layout.find("prism.Materials").is_some()
            && d.mounted.as_deref() == Some("prism.Materials")
    });
    p.act(2, "reopened and mounted", |_, r| {
        r.ok(true, "a closed tool opens again from the menu");
    });
    // Leave nothing open for the scenarios that follow.
    p.act(2, "close every tool", |w, _| {
        let open = w.resource::<DockState>().layout.open_tools();
        for t in open {
            w.write_message(StudioCommand::Dock(DockCmd::Close(t)));
        }
    });
    p.act(6, "all closed", |w, r| {
        r.ok(
            w.resource::<DockState>().layout.open_tools().is_empty(),
            "every Prism tool can be closed",
        );
    });
}

fn has(w: &World, id: &str, ty: &str) -> bool {
    studio(w)
        .scene
        .scene
        .as_ref()
        .and_then(|s| s.get(id))
        .is_some_and(|e| e.components.iter().any(|c| c.ty.ends_with(ty)))
}

fn set_search(w: &mut World, text: &str) {
    let input = {
        let mut q = w.query_filtered::<&bevy_prism::inspector::widgets::kit::search::SearchField, With<crate::add_dialog::AddSearch>>();
        q.iter(w).next().map(|f| f.input)
    };
    if let Some(input) = input
        && let Some(mut e) = w.get_mut::<EditableText>(input)
    {
        e.editor_mut().set_text(text);
        e.queue_edit(bevy::text::TextEdit::TextEnd(false));
    }
}

/// The Add Component dialog (item 1): categories, recents first, descriptions, search, keyboard,
/// scrolling. Runs with two lamps selected (D1's scene), where PointLight was added last.
pub fn add(p: &mut Prog) {
    p.shot(
        &std::env::var_os("PRISM_STUDIO_SHOTS").map(PathBuf::from),
        "i2_before_add",
    );
    p.act(
        3,
        "I2: open the Add Component dialog from its button",
        |w, r| {
            let button = w
                .query::<(Entity, &crate::details_ui::MenuButton)>()
                .iter(w)
                .find(|(_, k)| **k == crate::details_ui::MenuButton::Add)
                .map(|(e, _)| e);
            r.ok(button.is_some(), "Properties has the Add Component button");
            if let Some(b) = button {
                crate::add_dialog::open(w, b);
            }
        },
    );
    p.act(6, "the dialog's layout", |w, r| {
        use crate::add_dialog::{AddDialog, Row};
        let d = w.resource::<AddDialog>();
        r.ok(d.is_open(), "the dialog is open");
        let rows = d.rows();
        let heads: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Head(n, ..) => Some(n.clone()),
                _ => None,
            })
            .collect();
        r.ok(
            matches!(rows.first(), Some(Row::Head(n, ..)) if n == "Recent"),
            format!("the recent ones come first ({heads:?})"),
        );
        let internal = [
            "DeferredPrepassDoubleBuffer",
            "ComputedNode",
            "FeathersButton",
        ];
        let listed_wrong = (0..2000)
            .filter_map(|i| d.entry(i))
            .filter(|e| {
                internal.contains(&e.short.as_str()) && crate::add_dialog::group_of(e) != "Engine"
            })
            .count();
        r.ok(
            listed_wrong == 0,
            "engine internals are under Engine, not Rendering or UI",
        );
        let light = (0..2000)
            .filter_map(|i| d.entry(i))
            .any(|e| e.short == "PointLight" && crate::add_dialog::group_of(e) == "Rendering");
        r.ok(light, "PointLight is under Rendering");
        let first = match rows.get(1) {
            Some(Row::Item(i)) => d.entry(*i).map(|e| e.short.clone()),
            _ => None,
        };
        r.ok(
            first.as_deref() == Some("PointLight"),
            format!("the last added is the first row ({first:?})"),
        );
        let hl = d.highlighted().map(|e| e.short.clone());
        r.ok(
            hl.as_deref() != Some("PointLight") && hl.is_some(),
            format!("the highlight skips what both lamps have ({hl:?})"),
        );
        for want in ["Transform / Core", "Rendering", "Game"] {
            r.ok(heads.iter().any(|h| h == want), format!("category {want}"));
        }
        let order: Vec<usize> = heads
            .iter()
            .filter_map(|h| crate::add_dialog::ORDER.iter().position(|c| c == h))
            .collect();
        r.ok(
            order.windows(2).all(|p| p[0] < p[1]),
            "the categories are in the documented order",
        );
        r.ok(
            rows.iter()
                .any(|r| matches!(r, Row::Head(n, _, true) if n == "Engine")),
            "Engine is collapsed",
        );
        let with_doc = rows
            .iter()
            .filter_map(|r| match r {
                Row::Item(i) => d.entry(*i),
                _ => None,
            })
            .filter(|e| e.doc.is_some())
            .count();
        r.ok(
            with_doc >= 3,
            format!("entries carry a description ({with_doc})"),
        );
        let panel = d
            .root()
            .and_then(|e| w.get::<ComputedNode>(e))
            .map(|c| c.size());
        r.ok(
            panel.is_some_and(|s| s.x > 100.0 && s.y > 150.0),
            format!("the panel has a size ({panel:?})"),
        );
    });
    p.shot(
        &std::env::var_os("PRISM_STUDIO_SHOTS").map(PathBuf::from),
        "i2_add_dialog",
    );
    p.act(4, "scrolling", |w, r| {
        let list = w.resource::<crate::add_dialog::AddDialog>().list();
        let (size, content) = list
            .and_then(|l| w.get::<ComputedNode>(l))
            .map_or((Vec2::ZERO, Vec2::ZERO), |c| (c.size(), c.content_size()));
        r.ok(
            content.y > size.y,
            format!(
                "the list is taller than its view ({} > {})",
                content.y, size.y
            ),
        );
        r.ok(
            list.is_some_and(|l| w.get::<bevy::ui_widgets::ScrollArea>(l).is_some()),
            "and it is a scroll area, the wheel scrolls it",
        );
    });
    for _ in 0..4 {
        p.keys(&[], KeyCode::PageDown, 2);
    }
    p.act(
        6,
        "arrow keys move the highlight and keep it in view",
        |w, r| {
            let d = w.resource::<crate::add_dialog::AddDialog>();
            let sel = d.highlighted().map(|e| e.short.clone());
            let y = d
                .list()
                .and_then(|l| w.get::<bevy::ui::ScrollPosition>(l))
                .map_or(0.0, |s| s.y);
            r.ok(
                sel.is_some() && sel.as_deref() != Some("Name"),
                format!("PgDn moved the highlight ({sel:?})"),
            );
            r.ok(y > 0.0, format!("and the list scrolled with it ({y})"));
        },
    );
    p.act(2, "search by description or name", |w, _| {
        set_search(w, "spot");
    });
    p.act(8, "the matches", |w, r| {
        use crate::add_dialog::{AddDialog, Row};
        let d = w.resource::<AddDialog>();
        let rows = d.rows();
        let items = rows.iter().filter(|r| matches!(r, Row::Item(_))).count();
        let top = d.highlighted().map(|e| e.short.clone());
        r.ok(
            items >= 1 && items < 12,
            format!("\"spot\" filters the list ({items})"),
        );
        r.ok(
            top.as_deref() == Some("SpotLight"),
            format!("the best match is highlighted ({top:?})"),
        );
        chord(w, &[], KeyCode::Enter, true);
    });
    p.act(1, "release enter", |w, _| {
        chord(w, &[], KeyCode::Enter, false)
    });
    p.act(
        6,
        "enter adds to both selected entities and closes",
        |w, r| {
            r.ok(
                !w.resource::<crate::add_dialog::AddDialog>().is_open(),
                "the dialog closed",
            );
            r.ok(
                has(w, "lamp_a", "SpotLight") && has(w, "lamp_c", "SpotLight"),
                "SpotLight was added to both lamps",
            );
        },
    );
    p.act(2, "reopen: SpotLight is the newest recent", |w, r| {
        let button = w
            .query::<(Entity, &crate::details_ui::MenuButton)>()
            .iter(w)
            .find(|(_, k)| **k == crate::details_ui::MenuButton::Add)
            .map(|(e, _)| e);
        if let Some(b) = button {
            crate::add_dialog::open(w, b);
        }
        r.ok(button.is_some(), "the button is still there");
    });
    p.act(6, "recent order", |w, r| {
        let d = w.resource::<crate::add_dialog::AddDialog>();
        let first = match d.rows().get(1) {
            Some(crate::add_dialog::Row::Item(i)) => d.entry(*i).map(|e| e.short.clone()),
            _ => None,
        };
        r.ok(
            first.as_deref() == Some("SpotLight"),
            format!("the newest is on top ({first:?})"),
        );
        chord(w, &[], KeyCode::Escape, true);
    });
    p.act(1, "release esc", |w, _| {
        chord(w, &[], KeyCode::Escape, false)
    });
    p.act(4, "esc closes", |w, r| {
        r.ok(
            !w.resource::<crate::add_dialog::AddDialog>().is_open(),
            "esc closes the dialog",
        );
    });
}
