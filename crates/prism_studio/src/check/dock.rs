//! SH1 in the scripted check: the dock tree, hide and show, focus mode, splitters, presets,
//! reorder, maximise, the shell's zone as the right dock, `layout.ron`, `session.ron`.

use bevy_prism::inspector::shell::ShellLayout;
use bevy_prism::inspector::widgets::kit::SplitChanged;
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use prism_studio_core::dock::{Dock, Layout, SessionFile, Size};

use super::*;
use crate::dock::{DockCmd, DockHandle, DockState, DockTab, DockToggle, PanelBody};
use crate::scene_ui::HRegion;

const A: &str = "sh1_a.txt";
const B: &str = "sh1_b.txt";

#[cfg(target_os = "macos")]
const CHORD: &[KeyCode] = &[KeyCode::SuperLeft, KeyCode::AltLeft];
#[cfg(not(target_os = "macos"))]
const CHORD: &[KeyCode] = &[KeyCode::ControlLeft, KeyCode::AltLeft];

fn cmd(w: &mut World, c: DockCmd) {
    w.write_message(StudioCommand::Dock(c));
}

/// The rectangle of an entity, logical px.
fn rect(w: &World, e: Entity) -> Rect {
    match (w.get::<ComputedNode>(e), w.get::<UiGlobalTransform>(e)) {
        (Some(c), Some(t)) => screen_rect(c, t),
        _ => Rect::new(0.0, 0.0, 0.0, 0.0),
    }
}

fn panel(w: &World, id: &str) -> Rect {
    w.resource::<DockState>()
        .body(id)
        .map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |e| rect(w, e))
}

fn window(w: &mut World) -> Vec2 {
    let win = w
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(w)
        .map(|x| Vec2::new(x.width(), x.height()));
    win.unwrap_or(Vec2::new(1440.0, 900.0))
}

/// The right dock: Properties' body.
fn zone_rect(w: &World) -> Rect {
    panel(w, "studio.properties")
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.5
}

fn is_under(w: &World, mut e: Entity, ancestor: Entity) -> bool {
    loop {
        if e == ancestor {
            return true;
        }
        match w.get::<ChildOf>(e) {
            Some(p) => e = p.parent(),
            None => return false,
        }
    }
}

fn config_dir(w: &World) -> PathBuf {
    w.resource::<Studio>()
        .config_dir
        .clone()
        .expect("config dir")
}

pub fn sh1(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    // ---- the default layout: three docks and the bottom, the zone in the right dock ----------
    p.act(4, "back to the defaults", |w, _| {
        cmd(w, DockCmd::Reset);
        cmd(w, DockCmd::Open("studio.assets".into()));
        cmd(w, DockCmd::Open("studio.console".into()));
        cmd(w, DockCmd::Open("studio.properties".into()));
    });
    p.until("Properties in the right dock", 20, |w| {
        page_ready(w, pages::PROPERTIES)
    });
    p.act(6, "SH1 default layout", |w, r| {
        let win = window(w);
        let (h, a, d, c, z) = (
            panel(w, "studio.hierarchy"),
            panel(w, "studio.assets"),
            panel(w, "studio.docs"),
            panel(w, "studio.console"),
            zone_rect(w),
        );
        r.ok(
            h.width() > 200.0 && near(h.min.x, 0.0) && h.max.x <= d.min.x + 1.5,
            format!("the left dock holds Hierarchy, left of the document ({h:?})"),
        );
        r.ok(
            a.min.y >= h.max.y - 1.5 && near(a.min.x, h.min.x),
            "and Assets under Hierarchy",
        );
        r.ok(
            d.max.x <= z.min.x + 1.5 && near(z.max.x, win.x),
            format!(
                "the document is left of the right dock, which ends at the window's edge ({z:?})"
            ),
        );
        r.ok(
            c.min.y >= d.max.y - 1.5 && c.min.x >= d.min.x - 1.5 && c.max.x <= d.max.x + 1.5,
            format!("the bottom dock (Console) sits under the centre only ({c:?} under {d:?})"),
        );
        let (row, slot, limbo) = {
            let s = w.resource::<InspectorUi>().shell().expect("the shell");
            (
                s.row,
                w.resource::<DockState>()
                    .body("studio.properties")
                    .expect("Properties"),
                w.resource::<DockState>().limbo(),
            )
        };
        r.ok(
            w.get::<ChildOf>(row).map(ChildOf::parent) == Some(limbo)
                && w.get::<Node>(row).is_some_and(|n| n.display == Display::None),
            "the shell's zone row (rail, breadcrumb, sub-tabs) is parked and hidden: the right dock is Properties",
        );
        let width = w.resource::<ShellLayout>().width;
        r.ok(
            near(z.width(), width),
            format!(
                "the right dock keeps the width the shell is told ({} vs {width})",
                z.width()
            ),
        );
        r.ok(
            w.query::<&DockToggle>().iter(w).count() == 3,
            "the top bar has three dock toggles",
        );
        let details = w
            .query::<(Entity, &HRegion)>()
            .iter(w)
            .find(|(_, r)| **r == HRegion::Details)
            .map(|(e, _)| e);
        r.ok(
            details.is_some_and(|e| is_under(w, e, slot)),
            "Details is Properties, in the right dock, out of the Hierarchy page",
        );
        let hier = w
            .resource::<DockState>()
            .body("studio.hierarchy")
            .expect("body");
        r.ok(
            details.is_some_and(|e| !is_under(w, e, hier)),
            "and not inside Hierarchy",
        );
    });
    p.shot(shots, "sh1_default");

    // ---- hide and show each dock, by command and by key ----------------------------------------
    for (dock, id, name) in [
        (Dock::Left, "studio.hierarchy", "left"),
        (Dock::Bottom, "studio.console", "bottom"),
        (Dock::Right, "studio.properties", "right"),
    ] {
        p.act(3, &format!("hide the {name} dock"), move |w, _| {
            let before = panel(w, "studio.docs");
            w.insert_resource(Before(before));
            cmd(w, DockCmd::Toggle(dock));
        });
        p.act(6, &format!("the {name} dock is gone"), move |w, r| {
            let before = w.resource::<Before>().0;
            let gone = if dock == Dock::Right {
                zone_rect(w)
            } else {
                panel(w, id)
            };
            let d = panel(w, "studio.docs");
            r.ok(
                gone.width() < 1.0 && gone.height() < 1.0,
                format!("a hidden {name} dock takes no pixels ({gone:?})"),
            );
            let grew = if dock == Dock::Bottom {
                d.height() > before.height() + 100.0
            } else {
                d.width() > before.width() + 100.0
            };
            r.ok(
                grew,
                format!("and the document takes its place ({before:?} to {d:?})"),
            );
            r.ok(
                !w.resource::<DockState>().layout.shows(dock),
                "the layout says it is hidden",
            );
        });
        p.act(3, &format!("show the {name} dock"), move |w, _| {
            cmd(w, DockCmd::Toggle(dock));
        });
        p.act(6, &format!("the {name} dock is back"), move |w, r| {
            let before = w.resource::<Before>().0;
            let d = panel(w, "studio.docs");
            r.ok(
                near(d.width(), before.width()) && near(d.height(), before.height()),
                format!("showing the {name} dock restores its size ({d:?} vs {before:?})"),
            );
        });
    }
    p.keys(CHORD, KeyCode::Digit1, 4);
    p.act(6, "the left dock by its key", |w, r| {
        r.ok(
            !w.resource::<DockState>().layout.shows(Dock::Left),
            "Alt+Cmd+1 hides the left dock",
        );
    });
    p.keys(CHORD, KeyCode::Digit1, 4);
    p.act(6, "and shows it", |w, r| {
        r.ok(
            w.resource::<DockState>().layout.shows(Dock::Left),
            "and again shows it",
        );
    });

    // ---- focus mode ---------------------------------------------------------------------------
    p.act(3, "hide the bottom dock first", |w, _| {
        cmd(w, DockCmd::Toggle(Dock::Bottom));
    });
    p.keys(CHORD, KeyCode::Digit0, 8);
    p.act(6, "focus mode hides the three docks", |w, r| {
        let win = window(w);
        let d = panel(w, "studio.docs");
        r.ok(
            panel(w, "studio.hierarchy").width() < 1.0 && zone_rect(w).width() < 1.0,
            "Alt+Cmd+0 hides the docks",
        );
        r.ok(
            d.width() > win.x - 2.0,
            format!("the stage fills the window ({d:?})"),
        );
    });
    p.keys(CHORD, KeyCode::Digit0, 8);
    p.act(6, "focus mode off", |w, r| {
        let d = panel(w, "studio.docs");
        // the bottom dock was hidden before focus mode: it stays hidden, the other two return
        r.ok(
            panel(w, "studio.hierarchy").width() > 200.0 && zone_rect(w).width() > 300.0,
            "again restores the two docks that were showing",
        );
        r.ok(
            !w.resource::<DockState>().layout.shows(Dock::Bottom) && d.height() > 400.0,
            "and the bottom dock stays hidden, exactly as it was",
        );
        cmd(w, DockCmd::Toggle(Dock::Bottom));
    });

    // ---- splitters: a size goes into the tree, then into layout.ron ---------------------------
    p.act(6, "move the splitters", |w, _| {
        let handle = w
            .query::<(Entity, &DockHandle)>()
            .iter(w)
            .find(|(_, h)| h.target == Dock::Left.path())
            .map(|(e, _)| e)
            .expect("the left splitter");
        w.trigger(SplitChanged {
            entity: handle,
            size: 400.0,
        });
        let right = w
            .query::<(Entity, &DockHandle)>()
            .iter(w)
            .find(|(_, h)| h.target == Dock::Right.path())
            .map(|(e, _)| e)
            .expect("the right splitter");
        w.trigger(SplitChanged {
            entity: right,
            size: 500.0,
        });
    });
    p.act(3, "flush", |w, r| {
        let dock = w.resource::<DockState>();
        r.ok(
            dock.layout.size(Dock::Left.path()) == Some(Size::Px(400.0))
                && dock.layout.size(Dock::Right.path()) == Some(Size::Px(500.0)),
            "a moved splitter writes its size into the tree",
        );
        w.resource_mut::<DockState>().flush();
        let (saved, notice) = Layout::load(&config_dir(w));
        r.ok(
            notice.is_none() && saved == w.resource::<DockState>().layout,
            "layout.ron is the tree as it is",
        );
    });

    // ---- presets: the bodies survive ------------------------------------------------------------
    p.act(3, "Assets bottom", |w, _| {
        let b = w
            .resource::<DockState>()
            .body("studio.assets")
            .expect("assets");
        let kids = w
            .get::<Children>(b)
            .map(|c| c.iter().collect::<Vec<_>>())
            .unwrap_or_default();
        w.insert_resource(Kept(b, kids));
        cmd(w, DockCmd::Preset("Assets bottom".into()));
    });
    p.act(8, "Assets are in the bottom dock", |w, r| {
        let win = window(w);
        let (h, a, d) = (
            panel(w, "studio.hierarchy"),
            panel(w, "studio.assets"),
            panel(w, "studio.docs"),
        );
        r.ok(
            a.min.y >= d.max.y - 1.5 && a.width() >= d.width() - 2.0 && a.width() > 100.0,
            format!(
                "the preset puts Assets in the bottom dock, under the document ({a:?} / {d:?})"
            ),
        );
        r.ok(
            h.height() > win.y * 0.7,
            format!("and Hierarchy takes the left dock's full height ({h:?})"),
        );
        // (the column that is in the Assets dock: the tallest one there; an earlier project's
        // browser may still be in the world, laid out or not)
        let columns: Vec<Entity> = w
            .query_filtered::<Entity, With<crate::assets_ui::TreeColumn>>()
            .iter(w)
            .collect();
        let all: Vec<Rect> = columns.iter().map(|e| rect(w, *e)).collect();
        let tree = columns
            .into_iter()
            .map(|e| rect(w, e))
            .filter(|t| t.min.x >= a.min.x - 1.0 && t.max.x <= a.max.x + 1.0 && t.min.y >= a.min.y - 1.0)
            .max_by(|x, y| x.height().total_cmp(&y.height()))
            .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        r.ok(
            a.max.y - tree.max.y < 4.0 && tree.height() > 20.0,
            format!("the folder tree reaches the bottom of the Assets dock ({tree:?} / {a:?} / win {win:?} / doc {d:?} / hier {h:?} / columns {all:?})"),
        );
        let Kept(b, kids) = w.remove_resource::<Kept>().expect("kept");
        let now = w
            .get::<Children>(b)
            .map(|c| c.iter().collect::<Vec<_>>())
            .unwrap_or_default();
        r.ok(
            w.resource::<DockState>().body("studio.assets") == Some(b)
                && now == kids
                && !kids.is_empty(),
            "Assets is the same body with the same content: moved, not rebuilt",
        );
        r.ok(
            w.resource::<DockState>().layout.preset == "Assets bottom",
            "the layout names its preset",
        );
    });
    p.shot(shots, "sh1_assets_bottom");
    p.act(3, "Tall viewport", |w, _| {
        cmd(w, DockCmd::Preset("Tall viewport".into()));
    });
    p.act(8, "the bottom dock is its tab bar", |w, r| {
        let d = panel(w, "studio.docs");
        let c = panel(w, "studio.console");
        r.ok(
            c.height() < 1.0 && d.height() > 450.0,
            format!(
                "Tall viewport collapses the bottom dock to its tab bar ({c:?}, document {d:?})"
            ),
        );
        cmd(w, DockCmd::ToggleBottom);
    });
    p.act(8, "the chevron opens it", |w, r| {
        r.ok(
            panel(w, "studio.console").height() > 100.0,
            "the chevron opens the collapsed bottom dock",
        );
        cmd(w, DockCmd::Preset("Debug".into()));
    });
    p.act(8, "Debug", |w, r| {
        let c = panel(w, "studio.console");
        let bottom = w.resource::<DockState>().layout.size(Dock::Bottom.path());
        r.ok(
            bottom == Some(Size::Px(420.0)) && c.height() > 300.0,
            format!("Debug opens the bottom dock at 420 px ({c:?})"),
        );
        cmd(w, DockCmd::Reset);
    });

    // ---- reorder inside a group -----------------------------------------------------------------
    p.act(8, "reorder", |w, _| {
        let path = w
            .resource::<DockState>()
            .layout
            .find("studio.build")
            .expect("group");
        cmd(w, DockCmd::Open("studio.build".into()));
        cmd(
            w,
            DockCmd::Reorder {
                path,
                from: 1,
                to: 3,
            },
        );
    });
    p.act(8, "the strip follows", |w, r| {
        let path = w
            .resource::<DockState>()
            .layout
            .find("studio.build")
            .expect("group");
        let order = match w.resource::<DockState>().layout.node(&path) {
            Some(prism_studio_core::dock::Node::Tabs { panels, .. }) => panels.clone(),
            _ => Vec::new(),
        };
        r.ok(
            order.get(3).map(String::as_str) == Some("studio.build"),
            format!("a tab moved inside its group ({order:?})"),
        );
        r.ok(
            w.resource::<DockState>().shown("studio.build"),
            "and the shown tab stayed shown",
        );
        let tab = w
            .query::<(Entity, &DockTab)>()
            .iter(w)
            .find(|(_, t)| t.path == path && t.index == 3)
            .map(|(e, _)| e);
        r.ok(
            tab.is_some(),
            "the strip was drawn again with the new order",
        );
        cmd(w, DockCmd::Reset);
    });

    // ---- focus keys, maximise ------------------------------------------------------------------
    p.keys(
        &[KeyCode::ControlLeft, KeyCode::ShiftLeft],
        KeyCode::KeyA,
        6,
    );
    p.act(4, "Ctrl+Shift+A focuses Assets", |w, r| {
        r.ok(
            w.resource::<DockState>().focused.as_deref() == Some("studio.assets"),
            "the page keys are focus keys (Ctrl+Shift+A focuses Assets)",
        );
    });
    p.keys(&[KeyCode::ShiftLeft], KeyCode::Space, 8);
    p.act(8, "maximised", |w, r| {
        let win = window(w);
        let a = panel(w, "studio.assets");
        r.ok(
            w.resource::<DockState>().layout.maximised.as_deref() == Some("studio.assets")
                && a.width() > win.x - 2.0
                && a.height() > win.y - 110.0,
            format!("Shift+Space maximises the focused panel to the window ({a:?})"),
        );
    });
    p.shot(shots, "sh1_maximised");
    p.keys(&[], KeyCode::Escape, 8);
    p.act(8, "restored", |w, r| {
        r.ok(
            w.resource::<DockState>().layout.maximised.is_none()
                && panel(w, "studio.assets").width() < 400.0
                && panel(w, "studio.docs").width() > 100.0,
            format!(
                "Esc restores the layout (assets {:?}, docs {:?}, window {:?})",
                panel(w, "studio.assets"),
                panel(w, "studio.docs"),
                window(w)
            ),
        );
        let ids: Vec<String> = w
            .query::<&PanelBody>()
            .iter(w)
            .map(|b| b.0.clone())
            .collect();
        r.ok(
            ids.iter().filter(|i| i.as_str() == "studio.assets").count() == 1,
            "there is one body per panel through all of it",
        );
    });

    // ---- the pages the dock replaced -----------------------------------------------------------
    p.act(4, "dock.open replaces show_page", |w, _| {
        w.write_message(StudioCommand::ShowBuild);
    });
    p.until("Build is shown", 10, |w| is_on(w, pages::BUILD));
    p.act(2, "Build opened by Show", |w, r| {
        r.ok(
            is_on(w, pages::BUILD),
            "the Studio's own Show(page) (ShowBuild) opens the panel in its dock",
        );
    });

    // ---- session.ron: what was open comes back -----------------------------------------------
    {
        let root = root.to_path_buf();
        p.act(2, "two documents", move |w, _| {
            fs::write(root.join(A), "a\n").expect("a");
            fs::write(root.join(B), "b\n").expect("b");
            for rel in [A, B] {
                w.write_message(StudioCommand::OpenDocument {
                    rel: rel.into(),
                    line: None,
                });
            }
            w.write_message(StudioCommand::ActivateDocument(A.into()));
        });
    }
    {
        let root = root.to_path_buf();
        p.until("session.ron is written", 20, move |_| {
            let s = SessionFile::load(&root);
            s.docs.iter().any(|d| d == A)
                && s.docs.iter().any(|d| d == B)
                && s.active.as_deref() == Some(A)
        });
    }
    p.act(2, "close the project", |w, _| {
        w.resource_mut::<DockState>().flush();
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("the hub", 20, |w| !studio(w).is_open());
    {
        let root = root.to_path_buf();
        p.act(2, "open it again", move |w, r| {
            let s = SessionFile::load(&root);
            r.ok(
                s.docs.len() >= 2 && s.active.as_deref() == Some(A),
                format!("closing the project kept session.ron ({s:?})"),
            );
            w.write_message(StudioCommand::OpenProject(root.clone()));
        });
    }
    p.until("the session comes back", 40, |w| {
        studio(w).is_open()
            && studio(w).session().is_some_and(|s| {
                s.docs().get(A).is_some()
                    && s.docs().get(B).is_some()
                    && s.docs().active() == Some(A)
            })
    });
    p.act(4, "restored", |w, r| {
        r.ok(
            studio(w)
                .session()
                .is_some_and(|s| s.docs().active() == Some(A)),
            "reopening the project reopens its documents and the active one",
        );
        let (l, _) = Layout::load(&config_dir(w));
        r.ok(
            l.size(Dock::Left.path()).is_some(),
            "and the layout file is still readable",
        );
    });
    main_scene(p, root);
}

/// The main scene (`project.startup_scene`) opens with the project when there is no session to
/// restore; the last session's tabs win when there are some.
fn main_scene(p: &mut Prog, root: &Path) {
    const START: &str = "assets/start.scene.ron";
    {
        let root = root.to_path_buf();
        p.act(2, "name a main scene, close the project", move |w, _| {
            fs::write(
                root.join(START),
                prism_scene::format::template(prism_scene::Role::Level, "start"),
            )
            .expect("scene");
            // (an earlier section may have named a main scene already: replace the line)
            let m = fs::read_to_string(root.join("Prism.toml")).expect("manifest");
            let mut lines: Vec<String> = m
                .lines()
                .filter(|l| !l.trim_start().starts_with("startup_scene"))
                .map(str::to_string)
                .collect();
            let at = lines.iter().position(|l| l.trim() == "[project]");
            lines.insert(
                at.expect("[project]") + 1,
                "startup_scene = \"start.scene.ron\"".to_string(),
            );
            fs::write(root.join("Prism.toml"), lines.join("\n") + "\n").expect("manifest");
            w.resource_mut::<DockState>().flush();
            w.write_message(StudioCommand::CloseProject);
        });
    }
    p.until("the hub again", 20, |w| !studio(w).is_open());
    {
        let root = root.to_path_buf();
        p.act(2, "open it with a session", move |w, _| {
            // written here, with the project closed: nothing else writes it meanwhile
            let sf = SessionFile {
                docs: vec![A.to_string()],
                active: Some(A.to_string()),
                collapsed: Vec::new(),
                tools: Vec::new(),
                tool_active: None,
            };
            sf.save(&root).expect("session.ron");
            w.write_message(StudioCommand::OpenProject(root.clone()));
        });
    }
    p.until("the session tab is back", 40, |w| {
        studio(w)
            .session()
            .is_some_and(|s| s.docs().get(A).is_some())
    });
    p.act(20, "the session won", |w, r| {
        r.ok(
            studio(w).session().is_some_and(|s| {
                s.main_scene() == Some("start.scene.ron") && s.docs().get(START).is_none()
            }),
            "with a session to restore, its tabs open and the main scene does not",
        );
        w.write_message(StudioCommand::CloseProject);
    });
    p.until("the hub a third time", 20, |w| !studio(w).is_open());
    {
        let root = root.to_path_buf();
        p.act(2, "open it with no session", move |w, _| {
            let _ = fs::remove_file(root.join(".prism/session.ron"));
            w.write_message(StudioCommand::OpenProject(root.clone()));
        });
    }
    p.until("the main scene opens", 40, |w| {
        studio(w)
            .session()
            .is_some_and(|s| s.docs().get(START).is_some())
    });
    p.act(2, "the main scene is the document", |w, r| {
        r.ok(
            studio(w)
                .session()
                .is_some_and(|s| s.docs().active() == Some(START)),
            "with nothing to restore, the project opens its main scene",
        );
    });
    p.until("the main scene is starred in Assets", 30, |w| {
        crate::play_ui::support::text_on_screen(w, "\u{2605} start")
    });
}

#[derive(Resource)]
struct Before(Rect);

#[derive(Resource)]
struct Kept(Entity, Vec<Entity>);
