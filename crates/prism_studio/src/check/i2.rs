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
