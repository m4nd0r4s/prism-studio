//! The scripted check of **I8**: the Console (text visible in a short panel, follow only at the
//! bottom, fold, search, copy, 10,000 lines), the Profiler (analyses are opt-in and off is off),
//! and the graph tab on Prism's canvas.
//!
//! Everything runs on a copy of Volley (`i3::open_volley`), no game is built: the Console is fed
//! with notes, the Profiler reads the Studio itself.

use bevy::ui::ScrollPosition;
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use bevy_prism::inspector::widgets::node_canvas::NodeCanvas;
use bevy_prism::inspector_core::{
    GraphEditor, InspectorCommand, MaterialPreview, NodesPanelCommand, PreviewScene,
};
use prism_slp::Level;
use prism_slp::profile::Analysis;
use prism_studio_core::console::SourceRef;

use super::*;
use crate::console_ui::{ConsoleViewport, LINE_H, NewMessages};
use crate::dock::DockCmd;
use crate::graph_tab::support as gt;
use crate::play_ui::ConsoleCmd;
use crate::profiler_ui::support as prof;

/// The window height of the short panel check (logical px).
const SMALL_H: f32 = 520.0;

fn rect(w: &World, e: Entity) -> Rect {
    match (w.get::<ComputedNode>(e), w.get::<UiGlobalTransform>(e)) {
        (Some(c), Some(t)) => screen_rect(c, t),
        _ => Rect::new(0.0, 0.0, 0.0, 0.0),
    }
}

fn small_window(w: &mut World, h: Option<f32>) {
    let mut q = w.query_filtered::<&mut Node, With<crate::StudioRoot>>();
    if let Ok(mut n) = q.single_mut(w) {
        n.height = h.map_or(Val::Auto, Val::Px);
    }
}

fn viewport(w: &mut World) -> Option<Entity> {
    w.query_filtered::<Entity, With<ConsoleViewport>>()
        .iter(w)
        .next()
}

/// The screen rect of the text entity that reads `needle`, when one does.
fn text_rect(w: &mut World, needle: &str) -> Option<Rect> {
    let hits: Vec<Entity> = w
        .query::<(Entity, &Text)>()
        .iter(w)
        .filter(|(_, t)| t.0.contains(needle))
        .map(|(e, _)| e)
        .collect();
    hits.into_iter()
        .map(|e| rect(w, e))
        .find(|r| r.height() > 1.0)
}

/// The text `needle` is inside the viewport (every pixel of its box).
fn visible(w: &mut World, needle: &str) -> bool {
    let Some(vp) = viewport(w) else { return false };
    let v = rect(w, vp);
    text_rect(w, needle)
        .is_some_and(|t| t.min.y >= v.min.y - 1.0 && t.max.y <= v.max.y + 1.0 && v.height() > 10.0)
}

fn notes(w: &mut World, from: usize, to: usize) {
    let mut st = w.resource_mut::<Studio>();
    let s = st.session.as_mut().expect("a project is open");
    for i in from..to {
        s.play_mut().note(Level::Info, format!("I8 note {i}"), None);
    }
}

fn list(w: &World) -> &crate::console_ui::ConsoleState {
    &studio(w).play_view.list
}

pub fn on_volley(p: &mut Prog, _shots: &Option<PathBuf>) {
    console(p);
    profiler(p);
    graph(p);
    post_graph(p);
}

// ---- the Console -----------------------------------------------------------------------------

pub fn console(p: &mut Prog) {
    p.act(2, "I8: a short window, the Console open", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Reset));
        w.write_message(StudioCommand::Dock(DockCmd::Open("studio.console".into())));
        small_window(w, Some(SMALL_H));
    });
    p.act(8, "I8: 300 messages", |w, _| notes(w, 0, 300));
    p.until("I8: the last message is on screen", 15, |w| {
        visible(w, "I8 note 299")
    });
    p.act(2, "I8: the text is there in a short panel", |w, r| {
        let vp = viewport(w).expect("the list is built");
        let v = rect(w, vp);
        r.ok(
            v.height() > 10.0 && v.height() < 400.0,
            format!("the panel is short ({:.0} px)", v.height()),
        );
        r.ok(
            visible(w, "I8 note 299"),
            "the newest message is inside the viewport",
        );
        r.ok(
            text_rect(w, "I8 note 0").is_none(),
            "the oldest is not built (the list is virtual)",
        );
        let l = list(w);
        r.ok(
            l.built_rows > 3 && l.built_rows < 60,
            format!("only the rows near the viewport exist ({})", l.built_rows),
        );
        r.ok(
            l.following() && l.len() >= 300,
            format!("it follows the tail ({} entries)", l.len()),
        );
        let max = l.content_h() - l.viewport_h;
        r.ok(
            (l.scroll_y - max).abs() < 3.0 && max > 100.0,
            format!(
                "the scroll offset is the end of the content ({:.0} of {:.0})",
                l.scroll_y, max
            ),
        );
        // the component itself is the clamped offset (the old bug: it kept 1e7)
        let comp = w.get::<ScrollPosition>(vp).map(|s| s.y).unwrap_or(-1.0);
        r.ok(
            comp <= max + 3.0 && comp >= max - 3.0,
            format!("and so is ScrollPosition ({comp:.0})"),
        );
    });

    // follow only at the bottom
    p.act(4, "I8: scroll up", |w, _| {
        let vp = viewport(w).expect("the list is built");
        if let Some(mut s) = w.get_mut::<ScrollPosition>(vp) {
            s.y = 0.0;
        }
    });
    p.until("I8: the list lets go of the tail", 10, |w| list(w).detached);
    p.act(2, "I8: five more arrive", |w, _| notes(w, 300, 305));
    p.until("I8: the new messages are counted", 10, |w| {
        list(w).new_msgs >= 5
    });
    p.act(2, "I8: held position and the button", |w, r| {
        let l = list(w);
        r.ok(
            l.scroll_y < 3.0,
            format!("the position holds ({:.1})", l.scroll_y),
        );
        r.ok(
            text_rect(w, "I8 note 3").is_some(),
            "the top of the list is what shows",
        );
        let btn = w
            .query_filtered::<&Node, With<NewMessages>>()
            .iter(w)
            .next()
            .map(|n| n.display);
        r.ok(
            btn == Some(Display::Flex),
            "the '↓ N new messages' button shows",
        );
        let label = w.query::<&Text>().iter(w).any(|t| t.0.contains("5 new"));
        r.ok(label, "and says how many");
    });
    p.act(2, "I8: take me to the end", |w, _| {
        w.write_message(StudioCommand::Console(ConsoleCmd::ToEnd));
    });
    p.until("I8: following again, the last one in view", 10, |w| {
        list(w).following() && visible(w, "I8 note 304")
    });
    p.act(2, "I8: caught up", |w, r| {
        r.ok(list(w).new_msgs == 0, "the count is back to zero");
    });

    // a place is a link
    p.act(2, "I8: a line that names a file", |w, _| {
        let mut st = w.resource_mut::<Studio>();
        let s = st.session.as_mut().expect("a project is open");
        s.play_mut().note(
            Level::Warn,
            "I8 place note",
            Some(SourceRef {
                rel: "scripts/ship.gobo".into(),
                line: 7,
            }),
        );
    });
    p.until("I8: it is in view", 10, |w| visible(w, "I8 place note"));
    p.act(2, "I8: it is a link", |w, r| {
        let cmd = crate::play_ui::support::link_to(w, "scripts/ship.gobo");
        r.ok(
            matches!(cmd, Some(StudioCommand::OpenDocument { line: Some(7), .. })),
            format!("scripts/ship.gobo:7 opens the editor ({cmd:?})"),
        );
    });

    // multi-line: fold, search on the whole text, copy
    p.act(2, "I8: a panic with its backtrace", |w, _| {
        let mut st = w.resource_mut::<Studio>();
        let s = st.session.as_mut().expect("a project is open");
        s.play_mut().note(
            Level::Error,
            "thread 'main' panicked at src/a.rs:3\n   0: deepframe_marker::run\n   1: main",
            None,
        );
    });
    p.until("I8: it is the newest entry", 10, |w| {
        visible(w, "thread 'main' panicked")
    });
    p.act(2, "I8: one line while folded", |w, r| {
        r.ok(
            text_rect(w, "deepframe_marker").is_none(),
            "the backtrace is folded away",
        );
        let id = session(w).play().console().iter().last().map(|e| e.id);
        let h0 = list(w).content_h();
        w.insert_resource(Probe(id, h0));
        if let Some(id) = id {
            w.write_message(StudioCommand::Console(ConsoleCmd::ToggleExpand(id)));
        }
    });
    p.until("I8: unfolded", 10, |w| {
        text_rect(w, "deepframe_marker").is_some()
    });
    p.act(2, "I8: three lines now, still in view", |w, r| {
        let Probe(_, h0) = *w.resource::<Probe>();
        let grew = list(w).content_h() - h0;
        r.ok(
            (grew - 2.0 * LINE_H).abs() < 1.0,
            format!("the entry grew by two lines ({grew:.1} px)"),
        );
        r.ok(
            visible(w, "1: main"),
            "and the end of the list is still in view",
        );
    });
    p.act(2, "I8: search reads the whole entry", |w, _| {
        w.write_message(StudioCommand::Console(ConsoleCmd::SetSearch(
            "deepframe_marker".into(),
        )));
    });
    p.until("I8: only the panic passes", 10, |w| list(w).len() == 1);
    p.act(2, "I8: copy gives the whole text", |w, r| {
        let id = w.resource::<Probe>().0;
        let text = w
            .resource_mut::<Studio>()
            .run_console_list(&ConsoleCmd::Copy(id));
        r.ok(
            text.as_deref()
                .is_some_and(|t| t.contains("panicked") && t.contains("deepframe_marker::run")),
            format!("{text:?}"),
        );
        w.write_message(StudioCommand::Console(ConsoleCmd::SetSearch(String::new())));
    });
    p.until("I8: the filter is off", 10, |w| list(w).len() > 300);

    // 10,000 lines
    p.act(2, "I8: ten thousand lines", |w, _| notes(w, 305, 10_305));
    p.until("I8: the newest is in view", 20, |w| {
        visible(w, "I8 note 10304")
    });
    p.act(2, "I8: ten thousand lines cost what thirty do", |w, r| {
        let l = list(w);
        r.ok(
            l.len() >= 10_000 && l.built_rows < 60,
            format!("{} entries, {} rows built", l.len(), l.built_rows),
        );
        let max = l.content_h() - l.viewport_h;
        r.ok(
            (l.scroll_y - max).abs() < 3.0,
            format!("still at the end ({:.0} of {:.0})", l.scroll_y, max),
        );
    });
    p.act(2, "I8: the window is whole again", |w, _| {
        small_window(w, None);
    });
}

#[derive(Resource, Clone, Copy)]
struct Probe(Option<u64>, f32);

// ---- the Profiler ----------------------------------------------------------------------------

pub fn profiler(p: &mut Prog) {
    p.act(2, "I8: the Profiler, on the Studio", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Open("studio.profiler".into())));
    });
    p.until("I8: the Profiler shows", 10, |w| studio(w).profiler.shown);
    p.act(2, "I8: measure the Studio", |w, r| {
        r.ok(prof::press_source(w, false), "the Studio chip is there");
    });
    p.until("I8: the Studio's collector is on", 10, |w| {
        prof::studio_config(w).is_some_and(|c| c.active)
    });
    p.until("I8: frames are kept and the breakdown draws", 10, |w| {
        prof::studio_ring(w) > 5 && prof::rows(w, "breakdown") > 0
    });
    p.act(2, "I8: only the breakdown is on by default", |w, r| {
        let c = prof::studio_config(w).unwrap_or_default();
        r.ok(
            c.is_on(Analysis::Breakdown)
                && Analysis::ALL
                    .iter()
                    .filter(|a| **a != Analysis::Breakdown)
                    .all(|a| !c.is_on(*a)),
            "the heavier ones are off",
        );
        let marks = prof::studio_marks(w);
        r.ok(
            marks >= 8,
            format!("the marks are in the schedule ({marks})"),
        );
        r.ok(
            text_rect(w, "costs").is_some() || text_rect(w, "cost not measured").is_some(),
            "the breakdown shows its own cost",
        );
        r.ok(
            text_rect(w, "fps").is_some() && text_rect(w, "entities").is_some(),
            "the header has fps and entities",
        );
    });

    // the breakdown off: the ring only
    p.act(2, "I8: turn the breakdown off", |w, r| {
        r.ok(
            prof::press_analysis(w, Analysis::Breakdown),
            "the chip is there",
        );
    });
    p.until("I8: the breakdown stops", 10, |w| {
        prof::studio_config(w).is_some_and(|c| !c.is_on(Analysis::Breakdown))
            && prof::rows(w, "breakdown") == 0
    });
    p.act(2, "I8: one mark left, for the ring", |w, r| {
        let marks = prof::studio_marks(w);
        r.ok(
            marks == 1,
            format!("only the ring's last mark is in the schedule ({marks})"),
        );
    });

    // a heavier one on
    p.act(2, "I8: turn entities per archetype on", |w, r| {
        r.ok(
            prof::press_analysis(w, Analysis::Archetypes),
            "the chip is there",
        );
    });
    p.until("I8: the archetype table", 10, |w| {
        prof::rows(w, "archetypes") > 3
    });
    p.act(2, "I8: and it says what it costs", |w, r| {
        r.ok(
            text_rect(w, "costs").is_some(),
            "the archetype scan reports its cost",
        );
        r.ok(prof::press_analysis(w, Analysis::Archetypes), "turn it off");
    });
    p.until("I8: the table is gone", 10, |w| {
        prof::rows(w, "archetypes") == 0
    });

    // the flame graph, captured
    p.act(2, "I8: the flame graph, then capture a frame", |w, r| {
        r.ok(
            prof::press_analysis(w, Analysis::Breakdown),
            "the breakdown is back",
        );
        r.ok(prof::press_analysis(w, Analysis::Flame), "the flame chip");
        w.write_message(StudioCommand::Profiler(
            crate::profiler_ui::ProfilerCmd::Capture,
        ));
    });
    p.until("I8: spans", 15, |w| prof::rows(w, "flame") > 3);
    p.act(2, "I8: pause freezes the reading", |w, _| {
        w.write_message(StudioCommand::Profiler(
            crate::profiler_ui::ProfilerCmd::Pause,
        ));
    });
    p.act(20, "I8: pinned", |w, _| {
        w.write_message(StudioCommand::Profiler(
            crate::profiler_ui::ProfilerCmd::Pin,
        ));
    });
    p.until("I8: the comparison shows", 10, |w| {
        text_rect(w, "pinned").is_some()
    });
    p.act(2, "I8: resume", |w, _| {
        w.write_message(StudioCommand::Profiler(
            crate::profiler_ui::ProfilerCmd::Pause,
        ));
        w.write_message(StudioCommand::Profiler(
            crate::profiler_ui::ProfilerCmd::Pin,
        ));
    });

    // the game's side: the Studio tells it what to measure
    p.act(2, "I8: measure the game", |w, r| {
        r.ok(prof::press_source(w, true), "the Game chip is there");
    });
    p.until("I8: the game is told to measure", 10, |w| {
        prof::game_config(w).is_some_and(|c| c.active && c.wants(Analysis::Breakdown))
    });
    p.act(2, "I8: the game's heavier analyses are off", |w, r| {
        let c = prof::game_config(w).unwrap_or_default();
        r.ok(
            !c.is_on(Analysis::Flame) && !c.is_on(Analysis::Archetypes),
            "off by default",
        );
        r.ok(
            prof::press_analysis(w, Analysis::Sets),
            "turn the set time on",
        );
    });
    p.until("I8: the game's config follows", 10, |w| {
        prof::game_config(w).is_some_and(|c| c.is_on(Analysis::Sets))
    });
    p.until("I8: the Studio's own collector stopped", 10, |w| {
        prof::studio_marks(w) == 0
    });

    // leaving the tab: nothing is collected
    p.act(2, "I8: another tab takes the Profiler's place", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Open("studio.console".into())));
    });
    p.until("I8: off means off, in the game and the Studio", 10, |w| {
        !studio(w).profiler.shown
            && prof::game_config(w).is_some_and(|c| !c.active)
            && prof::studio_config(w).is_some_and(|c| !c.active)
            && prof::studio_marks(w) == 0
    });
}

// ---- the graph tab ---------------------------------------------------------------------------

const GRAPH: &str = "assets/demo/glow.pgraph";
const ASSET: &str = "demo/glow.pgraph";

/// The boxes of the tab's canvas.
fn boxes(w: &World) -> usize {
    gt::canvas(w)
        .and_then(|c| w.get::<NodeCanvas>(c))
        .map_or(0, |c| c.boxes.len())
}

fn applied(w: &World) -> usize {
    session(w)
        .docs()
        .get(GRAPH)
        .map_or(0, |d| d.history().applied)
}

fn dirty(w: &World) -> bool {
    session(w).docs().get(GRAPH).is_some_and(|d| d.is_dirty())
}

fn plan_key(w: &World) -> Option<String> {
    studio(w)
        .session()
        .and_then(|s| s.with_library(|l| prism_studio_core::previews::plan(l, ASSET)))
        .flatten()
        .map(|p| p.key)
}

#[derive(Resource)]
struct Key0(Option<String>);

#[derive(Resource)]
struct Applied0(usize);

pub fn graph(p: &mut Prog) {
    p.act(2, "I8: a new graph in demo/", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Reset));
        w.write_message(bevy_prism::inspector::InspectorUiCommand::Show(
            crate::pages::ASSETS,
        ));
    });
    p.act(4, "I8: the new-graph prompt", |w, _| {
        w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::GoTo(
            "demo".into(),
        )));
        w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::NewGraph));
    });
    name_prompt(p, "glow");
    p.keys(&[], KeyCode::Enter, 2);
    p.until("I8: the new graph exists", 60, |w| plan_key(w).is_some());
    p.act(2, "I8: open it", |w, _| {
        w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::Open(
            ASSET.into(),
        )));
        w.write_message(StudioCommand::Dock(DockCmd::Open("studio.console".into())));
        // the OS window may be narrow: the centre keeps room for the canvas
        for d in [
            prism_studio_core::dock::Dock::Left,
            prism_studio_core::dock::Dock::Right,
        ] {
            if w.resource::<crate::dock::DockState>().layout.shows(d) {
                w.write_message(StudioCommand::Dock(DockCmd::Toggle(d)));
            }
        }
    });
    p.until(
        "I8: the graph tab shows Prism's canvas with the output node",
        120,
        |w| studio(w).view.mode == crate::model::ViewMode::Graph && gt::shown(w) && boxes(w) == 1,
    );
    p.act(
        2,
        "I8: the tab is Prism's canvas, with a picture beside it",
        |w, r| {
            let canvas = gt::canvas(w);
            r.ok(
                canvas.is_some_and(|c| {
                    w.get::<NodeCanvas>(c)
                        .is_some_and(|n| n.active && !n.read_only)
                }),
                "the canvas is Prism's NodeCanvas, editable and active",
            );
            r.ok(
                w.resource::<GraphEditor>().current_path() == Some(ASSET),
                "it shows the document's session",
            );
            r.ok(
                gt::has_picture(w),
                "the final material's picture is docked beside it",
            );
            let key = plan_key(w);
            w.insert_resource(Key0(key));
            let a = applied(w);
            w.insert_resource(Applied0(a));
        },
    );

    // an edit on the canvas is the document's edit
    p.act(2, "I8: an edit on the canvas (a Time node)", |w, _| {
        w.write_message(NodesPanelCommand::AddNode {
            key: "op:Time".into(),
            at: (40.0, 200.0),
            from: None,
        });
    });
    p.until("I8: the canvas has two boxes", 40, |w| boxes(w) == 2);
    p.until("I8: the document got it", 40, |w| {
        doc_text(w, GRAPH).contains("Time") && dirty(w)
    });
    p.act(2, "I8: one step, dirty, compiled", |w, r| {
        let a0 = w.resource::<Applied0>().0;
        r.ok(
            applied(w) == a0 + 1,
            format!("one undo step ({a0} → {})", applied(w)),
        );
        r.ok(dirty(w), "the document is dirty (the tab's dot)");
        r.ok(
            gt::status(w).contains("nodes"),
            format!("the status says it compiled ({:?})", gt::status(w)),
        );
    });

    // Prism's workspace shows the same graph
    p.act(2, "I8: Prism's Nodes page", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Open("prism.Nodes".into())));
    });
    p.until("I8: Prism's Nodes page says 2 nodes", 60, |w| {
        crate::play_ui::support::text_on_screen(w, "2 nodes \u{b7}")
    });
    p.act(2, "I8: one copy of the graph", |w, r| {
        let session_nodes = w
            .resource::<GraphEditor>()
            .session(ASSET)
            .map(|s| s.graph.nodes.len());
        r.ok(
            session_nodes == Some(2) && doc_text(w, GRAPH).contains("Time"),
            "Prism's page, the session and the document agree (2 nodes)",
        );
        r.ok(
            boxes(w) == 2 && gt::shown(w),
            "and the tab keeps drawing it beside the page",
        );
        // an edit that comes in through Prism's command path reaches the document too
        w.write_message(NodesPanelCommand::AddNode {
            key: "op:Time".into(),
            at: (40.0, 320.0),
            from: None,
        });
    });
    p.until(
        "I8: Prism's edit is the document's, and the page follows",
        40,
        |w| {
            doc_text(w, GRAPH).matches("Time").count() >= 2
                && crate::play_ui::support::text_on_screen(w, "3 nodes \u{b7}")
        },
    );
    p.act(2, "I8: back to the tab", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Open("studio.console".into())));
    });
    p.until("I8: the tab shows all three boxes", 60, |w| {
        gt::shown(w) && boxes(w) == 3
    });

    // undo is the document manager's
    p.act(2, "I8: Cmd+Z on the canvas", |w, _| {
        let a = applied(w);
        w.insert_resource(Applied0(a));
    });
    p.keys(&[COMMAND], KeyCode::KeyZ, 3);
    p.until(
        "I8: the document undid one step and the canvas follows",
        60,
        |w| applied(w) < w.resource::<Applied0>().0 && boxes(w) == 2,
    );
    p.act(2, "I8: one undo, not two", |w, r| {
        let a0 = w.resource::<Applied0>().0;
        r.ok(
            applied(w) + 1 == a0,
            format!(
                "Cmd+Z moved the document's history by one ({a0} → {})",
                applied(w)
            ),
        );
        r.ok(
            doc_text(w, GRAPH).matches("Time").count() == 1,
            "and the text is the earlier one",
        );
    });
    p.keys(&[COMMAND, KeyCode::ShiftLeft], KeyCode::KeyZ, 3);
    p.until("I8: redo brings the box back", 60, |w| boxes(w) == 3);

    // save is the document's
    p.act(2, "I8: a new edit, saved at once with Cmd+S", |w, _| {
        w.write_message(NodesPanelCommand::AddNode {
            key: "op:Time".into(),
            at: (40.0, 440.0),
            from: None,
        });
    });
    p.until("I8: four boxes", 40, |w| boxes(w) == 4);
    p.keys(&[COMMAND], KeyCode::KeyS, 1);
    p.until(
        "I8: the file on disk has it and nothing is dirty",
        80,
        |w| {
            let root = studio(w)
                .session()
                .map(|s| s.project().root().to_path_buf());
            let on_disk = root
                .map(|r| std::fs::read_to_string(r.join(GRAPH)).unwrap_or_default())
                .unwrap_or_default();
            on_disk.matches("Time").count() >= 3 && !dirty(w)
        },
    );
    p.until("I8: the thumbnail's key changed with the file", 60, |w| {
        plan_key(w) != w.resource::<Key0>().0
    });

    // the final material, live
    p.act(
        2,
        "I8: the mesh, the light and the background are the preview's",
        |w, r| {
            r.ok(gt::press(w, "mesh.cube"), "the Cube chip");
            r.ok(gt::press(w, "light.sun"), "the Sun chip");
            r.ok(gt::press(w, "bg.checker"), "the Checker chip");
        },
    );
    p.until("I8: Prism's preview took them", 20, |w| {
        w.resource::<MaterialPreview>().scene == PreviewScene::Cube
    });
    p.act(2, "I8: orbit", |w, _| {
        w.write_message(InspectorCommand::PreviewOrbit {
            yaw: 0.6,
            pitch: 0.2,
        });
    });
    p.until("I8: the camera orbited", 20, |w| {
        w.resource::<MaterialPreview>().orbit.x > 0.5
    });
    p.act(2, "I8: Sphere again", |w, r| {
        r.ok(gt::press(w, "mesh.sphere"), "the Sphere chip");
    });
    p.until("I8: Sphere", 20, |w| {
        w.resource::<MaterialPreview>().scene == PreviewScene::Sphere
    });
}

// ---- a post graph (H2) -----------------------------------------------------------------------

const POST: &str = "assets/post/grade.pgraph";
const POST_ASSET: &str = "post/grade.pgraph";

fn post_boxes_ok(w: &World, n: usize) -> bool {
    studio(w).view.mode == crate::model::ViewMode::Graph && gt::shown(w) && boxes(w) == n
}

fn post_on_disk(w: &World) -> String {
    studio(w)
        .session()
        .map(|s| s.project().root().join(POST))
        .and_then(|f| std::fs::read_to_string(f).ok())
        .unwrap_or_default()
}

/// The Post button makes a `kind: Post` graph in `post/` that opens on the same canvas, passes the screen through, takes the screen's nodes,
/// saves, and has no material picture (a post node works on a camera pixel).
pub fn post_graph(p: &mut Prog) {
    p.act(2, "H2: a new post graph", |w, _| {
        w.write_message(StudioCommand::Dock(DockCmd::Reset));
        w.write_message(bevy_prism::inspector::InspectorUiCommand::Show(
            crate::pages::ASSETS,
        ));
    });
    p.act(4, "H2: the new-post-graph prompt (in post/)", |w, _| {
        w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::GoTo(
            String::new(),
        )));
        w.write_message(StudioCommand::Assets(
            crate::browser::AssetCmd::NewPostGraph,
        ));
    });
    name_prompt(p, "grade");
    p.keys(&[], KeyCode::Enter, 2);
    p.until("H2: the post graph is on disk", 60, |w| {
        !post_on_disk(w).is_empty()
    });
    p.act(
        2,
        "H2: it is a post graph that passes the screen through",
        |w, r| {
            let text = post_on_disk(w);
            r.ok(text.contains("kind: Post"), "kind: Post");
            r.ok(
                text.contains("PostOutput") && text.contains("Input(\"color\")"),
                "the screen's colour goes to PostOutput",
            );
            r.ok(
                text.contains("host: \"grade\""),
                "its host is the PostProcessMaterial `grade`",
            );
            w.write_message(StudioCommand::Assets(crate::browser::AssetCmd::Open(
                POST_ASSET.into(),
            )));
            w.write_message(StudioCommand::Dock(DockCmd::Open("studio.console".into())));
            for d in [
                prism_studio_core::dock::Dock::Left,
                prism_studio_core::dock::Dock::Right,
            ] {
                if w.resource::<crate::dock::DockState>().layout.shows(d) {
                    w.write_message(StudioCommand::Dock(DockCmd::Toggle(d)));
                }
            }
        },
    );
    p.until(
        "H2: the graph tab draws the screen and the output",
        120,
        |w| post_boxes_ok(w, 2),
    );
    p.act(
        2,
        "H2: it is the editable canvas, and Sample Source is in the palette",
        |w, r| {
            let canvas = gt::canvas(w);
            r.ok(
                canvas.is_some_and(|c| {
                    w.get::<NodeCanvas>(c)
                        .is_some_and(|n| n.active && !n.read_only)
                }),
                "Prism's NodeCanvas, editable",
            );
            r.ok(
                w.resource::<GraphEditor>().current_path() == Some(POST_ASSET),
                "it shows the document's session",
            );
            w.write_message(NodesPanelCommand::AddNode {
                key: "call:bevy_prism::post::sample_source".into(),
                at: (40.0, 200.0),
                from: None,
            });
        },
    );
    p.until(
        "H2: Sample Source is a box and the document has it",
        60,
        |w| post_boxes_ok(w, 3) && doc_text(w, POST).contains("sample_source"),
    );
    p.keys(&[COMMAND], KeyCode::KeyS, 1);
    p.until("H2: saved, and still a post graph on disk", 80, |w| {
        let on_disk = post_on_disk(w);
        on_disk.contains("sample_source") && on_disk.contains("kind: Post")
    });
}
