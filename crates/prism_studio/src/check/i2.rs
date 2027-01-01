//! The scripted check of **integration round 2 (I2)**: Properties, Prism's tools as dock tabs,
//! the Add Component dialog, the Game view's size, the debugger, and components from code.

use prism_studio_core::dock::Dock;

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::dock::{DockCmd, DockState};
use crate::scene_model::SceneCmd;

/// Every registered Prism page, through its Window ▸ Prism entry and its palette command: a tab
/// in the right dock (the bottom one for logs and timelines), mounted, closable, saved per project.
pub fn tools(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    p.act(
        3,
        "I2: every Prism page has a Window > Prism entry and a palette command",
        |w, r| {
            let live = crate::pages::prism_tools(w.resource::<PageRegistry>());
            r.ok(
                live.len() >= 8,
                format!("the shell registers Prism's pages ({})", live.len()),
            );
            let menus = crate::menu::tree(&[], &[]);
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
    p.act(
        2,
        "I2: the two launch modes are in the menu, the palette and the bar",
        |w, r| {
            let menus = crate::menu::tree(&[], &[]);
            let entries = crate::menu::entries(&menus);
            let find = |c: StudioCommand| entries.iter().find(|e| e.cmd == c);
            let play = find(StudioCommand::TogglePlay);
            let run = find(StudioCommand::RunStandalone);
            r.ok(
                play.is_some() && run.is_some(),
                "the Build menu has Play (debug) and Run Standalone",
            );
            r.ok(
                play.is_some_and(|e| e.title.contains("debug"))
                    && run.is_some_and(|e| e.title.contains("release")),
                "and says which is which (debug / release)",
            );
            r.ok(
                play.and_then(|e| e.key).is_some()
                    && run.and_then(|e| e.key).is_some()
                    && play.and_then(|e| e.key) != run.and_then(|e| e.key),
                format!(
                    "with different shortcuts ({:?} / {:?})",
                    play.and_then(|e| e.key),
                    run.and_then(|e| e.key)
                ),
            );
            let mut keys: Vec<&str> = entries.iter().filter_map(|e| e.key).collect();
            let n = keys.len();
            keys.sort();
            keys.dedup();
            r.ok(
                keys.len() == n,
                format!("no two menu entries share a shortcut ({n})"),
            );
            let reg = w.resource::<bevy_prism::inspector::shell::commands::CommandRegistry>();
            r.ok(
                reg.get("studio.play").is_some() && reg.get("studio.run_standalone").is_some(),
                "the palette has both commands",
            );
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
            let dock = path.as_deref().and_then(|p| d.layout.dock_of(p));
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
                .is_ok_and(|s| s.contains("prism.Materials") && s.contains("prism.Particles"))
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
            (1..12).contains(&items),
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

// ---- Play against the real Volley ------------------------------------------------------------

use super::volley::{copy_dir, find};
use crate::debug_ui::DebugCmd;
use crate::game_view::{GameCmd, GamePicture, GamePreset, GameStage, GameView};
use prism_studio_core::debug::State as DbgState;
use prism_studio_core::embed::EmbedStatus;

const SHIP: &str = "scripts/ship.gobo";

/// The first statement of `Ship::update` (runs every frame), found in the script so edits above it do not move the check.
fn ship_line() -> u32 {
    find()
        .and_then(|d| fs::read_to_string(d.join(SHIP)).ok())
        .and_then(|s| s.lines().position(|l| l.contains("res<ArenaLimits>()")))
        .map_or(40, |i| i as u32 + 1)
}

fn exe() -> Option<PathBuf> {
    super::volley_exe()
}

/// The stage's and the picture's rectangle, logical px, and the picture's pixel size.
fn game_rects(w: &mut World) -> Option<(Vec2, Vec2, UVec2)> {
    let stage = w
        .query_filtered::<&ComputedNode, With<GameStage>>()
        .iter(w)
        .next()
        .map(|n| n.size() * n.inverse_scale_factor())?;
    let pic = w
        .query_filtered::<&ComputedNode, With<GamePicture>>()
        .iter(w)
        .next()
        .map(|n| n.size() * n.inverse_scale_factor())?;
    Some((stage, pic, w.resource::<GameView>().picture))
}

/// Play (debug): embedded, aspect kept, the debugger attaches by itself, a breakpoint in
/// `ship.gobo` stops the game and Continue resumes it. Needs Volley's debug build with `studio`.
pub fn play(p: &mut Prog, shots: &Option<PathBuf>, tmp: &Path) {
    let (Some(src), Some(exe)) = (find(), exe()) else {
        p.act(1, "I2: no Volley build with the studio feature", |_, r| {
            r.ok(true, "no Volley binary: I2's Play scenario is skipped");
        });
        return;
    };
    let dir = tmp.join("i2");
    {
        let (dir, src, exe) = (dir.clone(), src.clone(), exe.clone());
        p.act(2, "I2: open a copy of Volley", move |w, _| {
            copy_dir(&src.join("assets"), &dir.join("assets"));
            copy_dir(&src.join("scripts"), &dir.join("scripts"));
            super::volley::copy_manifests(&src, &dir);
            let _ = fs::write(
                dir.join("Cargo.toml"),
                "[package]\nname = \"volley\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            );
            let _ = fs::create_dir_all(dir.join(".prism"));
            let _ = fs::write(
                dir.join(".prism/last_good_build.json"),
                serde_json::json!({"exe": exe, "linked": true, "at": 1}).to_string(),
            );
            w.write_message(StudioCommand::OpenProject(dir.clone()));
        });
    }
    p.until("the project", 60, |w| {
        studio(w).is_open() && studio(w).scripts.table.behaviour("ship::Ship").is_some()
    });
    // the game's types: a build with the link dumps its registry, Add Component > Game lists them
    {
        let exe = exe.clone();
        p.act(2, "I2: the build's schema dump", move |w, _| {
            if let Some(s) = studio(w).session() {
                s.dump_schema(&exe);
            }
        });
    }
    {
        let dir = dir.clone();
        p.until("the schema file is written", 600, move |_| {
            dir.join(".prism/schema/game.json").is_file()
        });
    }
    p.act(4, "I2: every game component is under Game", |w, r| {
        let entries = crate::details_ui::picker_entries(w);
        for name in ["Player", "Enemy", "Bullet", "GameCamera"] {
            let e = entries.iter().find(|e| e.short == name);
            r.ok(
                e.is_some_and(|e| crate::add_dialog::group_of(e) == "Game"),
                format!(
                    "{name} is in Add Component > Game ({:?})",
                    e.map(|e| e.category.clone())
                ),
            );
        }
    });
    // and Details has their fields, which the Studio does not link (bead nq1.67)
    {
        let dir = dir.clone();
        p.until("the game's types are written", 600, move |_| {
            dir.join(".prism/schema")
                .join(prism_studio_core::pkg::rebuild::GAME_TYPES_FILE)
                .is_file()
        });
    }
    p.act(2, "I2: open the arena", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/levels/arena.scene.ron".into(),
            line: None,
        });
    });
    p.until("the arena is open", 120, |w| {
        studio(w)
            .scene
            .scene
            .as_ref()
            .is_some_and(|s| s.get("enemy_0_0").is_some())
    });
    p.act(2, "I2: select an enemy", |w, _| {
        w.write_message(StudioCommand::Scene(SceneCmd::Select {
            id: "enemy_0_0".into(),
            extend: false,
            range: false,
        }));
    });
    p.act(8, "I2: Details knows the game's component", |w, r| {
        use prism_scene::schema::Ty;
        let v = crate::details_ui::view(w);
        let enemy = v
            .as_ref()
            .and_then(|v| v.comps.iter().find(|c| c.short == "Enemy"));
        let fields: Vec<(String, Ty)> = match enemy.map(|c| &c.ty) {
            Some(Ok(Ty::Struct { fields, .. })) => fields
                .iter()
                .map(|f| (f.name.clone(), f.ty.clone()))
                .collect(),
            _ => Vec::new(),
        };
        let int = || Ty::Int { signed: true };
        // `hp`, `hx` and `hy` are not in the files: only the game's schema has them
        let want = [
            ("row", int()),
            ("col", int()),
            ("hp", int()),
            ("hx", Ty::Float),
            ("hy", Ty::Float),
        ];
        r.ok(
            fields.iter().map(|(n, t)| (n.as_str(), t.clone())).eq(want),
            format!("`Enemy` has every field, typed, in declaration order ({fields:?})"),
        );
        r.ok(
            enemy.is_some_and(|c| {
                c.default
                    .as_ref()
                    .is_some_and(|d| d.to_ron().contains("hp"))
            }),
            format!(
                "and its default value ({:?})",
                enemy.and_then(|c| c.default.as_ref()).map(|d| d.to_ron())
            ),
        );
    });
    // the breakpoint is set while nothing runs: the debugger sends it when it attaches
    {
        // the game runs the scripts of Volley's own folder (the paths in its debug info), so the
        // breakpoint is on that file
        let real = src.join(SHIP).to_string_lossy().to_string();
        p.act(3, "I2: a breakpoint in ship.gobo", move |w, r| {
            let on = w
                .resource_mut::<Studio>()
                .debug
                .dbg
                .toggle_breakpoint(&real, ship_line());
            r.ok(on, "a breakpoint on ship.gobo");
        });
    }
    p.act(
        3,
        "the Game tab, the Debugger tab, then Play (debug)",
        |w, _| {
            w.write_message(StudioCommand::ShowGame);
            w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Open(
                "studio.debugger".into(),
            )));
            w.write_message(StudioCommand::PlayLastGood);
        },
    );
    p.until("the game streams", 900, |w| {
        studio(w)
            .session()
            .is_some_and(|s| s.play().embed().status() == EmbedStatus::Streaming)
            && w.resource::<GameView>().showing()
    });
    p.until(
        "the debugger attached by itself and stopped at the breakpoint",
        900,
        |w| {
            static N: AtomicUsize = AtomicUsize::new(0);
            if N.fetch_add(1, Ordering::Relaxed) % 300 == 299 {
                let s = studio(w);
                eprintln!(
                    "I2: the debugger is {:?} ({:?}), breakpoints {:?}, the game {:?}",
                    s.debug.dbg.state,
                    s.debug.dbg.note,
                    s.debug.dbg.breakpoints,
                    s.session().map(|x| x.play().state().label()),
                );
            }
            studio(w).debug.dbg.state == DbgState::Stopped && !studio(w).debug.dbg.stack.is_empty()
        },
    );
    p.act(10, "I2: attached and stopped", |w, r| {
        let paused = crate::play_ui::support::text_on_screen(w, "Paused at");
        let s = studio(w);
        r.ok(
            s.session()
                .is_some_and(|x| x.play().mode() == prism_studio_core::play::PlayMode::Debug),
            "Play is the debug launch",
        );
        r.ok(
            s.debug
                .stopped_at()
                .is_some_and(|(p, l)| p.ends_with(SHIP) && l == ship_line()),
            format!(
                "the game stopped at ship.gobo:{} ({:?}, reason {})",
                ship_line(),
                s.debug.stopped_at(),
                s.debug
                    .dbg
                    .stop
                    .as_ref()
                    .map(|x| x.reason.clone())
                    .unwrap_or_default()
            ),
        );
        r.ok(paused, "the Debugger says \"Paused at …\"");
        if let Some(n) = s
            .session()
            .and_then(|x| x.play().pid())
            .and_then(super::s13::os_windows)
        {
            r.ok(
                n == 0,
                format!("the game owns no OS window ({n} listed): it is embedded in the Game tab"),
            );
        }
    });
    p.act(2, "I2: Continue (the breakpoint cleared first)", |w, _| {
        w.write_message(StudioCommand::Debug(DebugCmd::ClearBreakpoints));
        w.write_message(StudioCommand::Debug(DebugCmd::Continue));
    });
    p.until("running again", 120, |w| {
        studio(w).debug.dbg.state == DbgState::Running
    });
    p.act(40, "I2: it keeps running", |w, r| {
        r.ok(
            studio(w).debug.dbg.state == DbgState::Running,
            "Continue resumes the game and it keeps running",
        );
        r.ok(
            crate::play_ui::support::text_on_screen(w, "Attached to"),
            "the Debugger's status reads \"Attached to …\"",
        );
    });
    // ---- the Game view's shape (the stop opened the script: the Game tab comes back) ----
    p.act(2, "I2: back to the Game tab", |w, _| {
        w.write_message(StudioCommand::ShowGame);
    });
    p.until("the stage is on screen", 120, |w| {
        game_rects(w).is_some_and(|(s, p, _)| s.x > 100.0 && p.x > 10.0)
    });
    p.until(
        "Fit re-renders at the stage's shape (debounced)",
        400,
        |w| {
            game_rects(w).is_some_and(|(s, _, px)| {
                let st = s.x / s.y;
                ((px.x as f32 / px.y as f32) - st).abs() / st < 0.05
            }) && w.resource::<GameView>().lit > 0.2
        },
    );
    p.act(
        10,
        "I2: Fit keeps the picture's aspect inside the stage",
        |w, r| {
            let Some((stage, pic, px)) = game_rects(w) else {
                r.ok(false, "the stage and the picture exist");
                return;
            };
            let want = px.x as f32 / px.y as f32;
            let got = pic.x / pic.y;
            r.ok(
                (want - got).abs() / want < 0.02,
                format!(
                    "the picture is not stretched ({px:?} drawn {pic:?}: {got:.3} vs {want:.3})"
                ),
            );
            r.ok(
                pic.x <= stage.x + 1.5 && pic.y <= stage.y + 1.5,
                format!("and it is inside the stage ({pic:?} in {stage:?})"),
            );
            let fit = px.x as f32 / px.y as f32;
            let st = stage.x / stage.y;
            r.ok(
                (fit - st).abs() / st < 0.05,
                format!("Fit renders at the stage's aspect ({fit:.3} vs {st:.3})"),
            );
        },
    );
    p.shot(shots, "i2_game_fit");
    p.act(2, "I2: a fixed 800x600", |w, _| {
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(
            GamePreset::P800x600,
        )));
    });
    p.until("the picture is 800x600", 240, |w| {
        w.resource::<GameView>().picture == UVec2::new(800, 600)
    });
    p.act(
        12,
        "I2: a 4:3 picture is letterboxed in the wide stage, not stretched",
        |w, r| {
            let Some((stage, pic, _)) = game_rects(w) else {
                r.ok(false, "the stage and the picture exist");
                return;
            };
            r.ok(
                (pic.x / pic.y - 800.0 / 600.0).abs() < 0.03,
                format!("the drawn picture keeps 4:3 ({pic:?})"),
            );
            r.ok(
                pic.x <= stage.x + 1.5 && pic.y <= stage.y + 1.5,
                format!("inside the stage ({pic:?} in {stage:?})"),
            );
            w.write_message(StudioCommand::Game(GameCmd::SetPreset(GamePreset::Native)));
        },
    );
    p.until("1:1 renders at the stage's own pixels", 300, |w| {
        let Some((stage, _, px)) = game_rects(w) else {
            return false;
        };
        let scale = w
            .query_filtered::<&ComputedNode, With<GameStage>>()
            .iter(w)
            .next()
            .map_or(1.0, |n| 1.0 / n.inverse_scale_factor());
        (px.x as f32 - stage.x * scale).abs() <= 3.0 && (px.y as f32 - stage.y * scale).abs() <= 3.0
    });
    p.act(6, "I2: 1:1", |_, r| {
        r.ok(true, "1:1 matches the stage in device pixels")
    });
    p.act(2, "I2: back to Fit", |w, _| {
        w.write_message(StudioCommand::Game(GameCmd::SetPreset(GamePreset::Fit)));
    });
    p.act(2, "I2: the bottom dock hides, the stage grows", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::Toggle(
            Dock::Bottom,
        )));
    });
    p.until("the picture follows the stage's new size", 400, |w| {
        let Some((stage, _, px)) = game_rects(w) else {
            return false;
        };
        let scale = w
            .query_filtered::<&ComputedNode, With<GameStage>>()
            .iter(w)
            .next()
            .map_or(1.0, |n| 1.0 / n.inverse_scale_factor());
        (px.x as f32 - stage.x * scale).abs() <= 3.0 && (px.y as f32 - stage.y * scale).abs() <= 3.0
    });
    p.until("the picture is drawn at the new size", 240, |w| {
        game_rects(w).is_some_and(|(_, pic, _)| pic.x > 1.0 && pic.y > 1.0)
    });
    p.act(6, "I2: Fit followed the resize", |w, r| {
        let Some((stage, pic, px)) = game_rects(w) else {
            r.ok(false, "stage and picture");
            return;
        };
        r.ok(
            (pic.x / pic.y - px.x as f32 / px.y as f32).abs() < 0.03,
            format!("still not stretched ({pic:?} for {px:?} in {stage:?})"),
        );
    });
    p.shot(shots, "i2_game_resized");
    // ---- components from code in Properties (A): every component of a live entity has a row ----
    for i in 0..10usize {
        p.act(2, "I2: select a running entity", move |w, _| {
            let id = studio(w)
                .session()
                .and_then(|s| {
                    s.play()
                        .snapshot()
                        .map(|s| s.rows.iter().map(|r| r.id).collect::<Vec<_>>())
                })
                .and_then(|ids| ids.get(i).copied());
            w.write_message(StudioCommand::Live(crate::play_ui::LiveCmd::Select(id)));
        });
        p.act(14, "I2: its Properties", move |w, r| {
            let Some(id) = studio(w).session().and_then(|s| s.play().selected_entity()) else {
                return;
            };
            let Some(entity) = studio(w).session().and_then(|s| s.play().entity().cloned()) else {
                return;
            };
            if entity.id != id {
                return;
            }
            let Some(v) = crate::details_ui::view(w) else { return };
            LIVE_SEEN.fetch_add(1, Ordering::Relaxed);
            let unreflected: Vec<String> = entity
                .components
                .iter()
                .filter(|c| c.value.is_none() && !c.path.starts_with("gobo::behaviour::"))
                .map(|c| c.name.clone())
                .collect();
            r.ok(
                v.comps.len() == entity.components.len(),
                format!(
                    "{}: Properties has a row for each of the {} components ({} shown)",
                    entity.name.clone().unwrap_or_default(),
                    entity.components.len(),
                    v.comps.len()
                ),
            );
            UNREFLECTED.fetch_add(unreflected.len(), Ordering::Relaxed);
            let bad: Vec<&String> = unreflected
                .iter()
                .filter(|name| {
                    !v.comps.iter().any(|c| {
                        c.short == **name
                            && matches!(&c.ty, Err(m) if m.contains("derive(Reflect)") && m.contains("register"))
                    })
                })
                .collect();
            r.ok(
                bad.is_empty(),
                format!("its {} unreflected components ({unreflected:?}) are read-only rows with the hint (missing: {bad:?})", unreflected.len()),
            );
        });
    }
    p.act(2, "I2: the unreflected rows", |_, r| {
        r.ok(
            LIVE_SEEN.load(Ordering::Relaxed) > 0,
            format!(
                "live entities were read ({})",
                LIVE_SEEN.load(Ordering::Relaxed)
            ),
        );
        r.ok(
            true,
            format!(
                "{} components without reflection were shown read-only",
                UNREFLECTED.load(Ordering::Relaxed)
            ),
        );
    });
    // the hand test of I3: a script edited while the game runs
    super::i3::on_volley(p);
    p.act(2, "I2: Stop", |w, _| {
        w.write_message(StudioCommand::Stop);
    });
    p.until("the game has ended", 60, |w| {
        !studio(w)
            .session()
            .is_some_and(|s| s.play().state().has_process())
    });
    p.act(2, "close", |w, _| {
        w.write_message(StudioCommand::CloseProject);
    });
    // the typing of the I3 hand test left `ship.gobo` unsaved: closing asks, the check discards
    p.act(
        4,
        "I3: closing asks about the typed script; discard it",
        |w, r| {
            r.ok(
                matches!(studio(w).prompts.front(), Some(Prompt::CloseProject)),
                "closing the project asks about the unsaved script",
            );
            w.write_message(StudioCommand::Answer(Answer::Discard));
        },
    );
    p.until("back at the hub", 20, |w| !studio(w).is_open());
}

static LIVE_SEEN: AtomicUsize = AtomicUsize::new(0);
static UNREFLECTED: AtomicUsize = AtomicUsize::new(0);

/// Edit mode: what `#[require]` brings in is listed as implied, and the note says what the Edit
/// World cannot show. Runs with the D1 lamps selected.
pub fn implied(p: &mut Prog) {
    p.act(4, "I2: implied components in Edit mode", |w, r| {
        let Some(v) = crate::details_ui::view(w) else {
            r.ok(false, "Properties has an entity");
            return;
        };
        let scene: Vec<String> = v.comps.iter().map(|c| c.short.clone()).collect();
        r.ok(
            !v.implied.is_empty(),
            format!("a lamp has implied components ({:?})", v.implied),
        );
        r.ok(
            v.implied.iter().all(|(n, _)| !scene.contains(n)),
            "none of them is a component the scene lists",
        );
        r.ok(
            crate::play_ui::support::text_on_screen(w, "Implied by the components"),
            "Properties lists them under a collapsed header",
        );
        r.ok(
            crate::play_ui::support::text_on_screen(
                w,
                "the Edit World does not run the game's code",
            ),
            "and says that the game's own systems are not run in Edit mode",
        );
        r.ok(
            !crate::play_ui::support::text_on_screen(w, "required by "),
            "the implied rows are folded until opened",
        );
        w.write_message(StudioCommand::Scene(
            crate::scene_model::SceneCmd::ToggleSection(format!("{}/@implied", v.id)),
        ));
    });
    p.act(8, "I2: open the implied list", |w, r| {
        r.ok(
            crate::play_ui::support::text_on_screen(w, "required by "),
            "opened: each row says which component requires it",
        );
    });
}
