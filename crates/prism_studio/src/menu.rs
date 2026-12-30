//! The menu bar of docs/studio-ux.md §4.2: one tree of commands, drawn by the platform.
//!
//! On macOS the menus are the **native menu bar** (`muda`, [`native`]); the tree itself is plain
//! data ([`tree`]) so a later in-window bar for Windows and Linux can draw the same entries. An
//! entry is a [`StudioCommand`] with a title, a key and an `enabled` rule ([`enabled`]); choosing
//! one writes the command, exactly as a button or the palette does.
//!
//! Keys: only chords the Studio's own key map already owns ([`crate::commands::keymap`]) and the
//! dock's `⌥⌘1`…`⌥⌘3` are given to the native bar, because AppKit hands a key it matched to the
//! menu and never to the window. Bare keys (`F`, `H`, `⌫`) and the text editing chords (`⌘C`,
//! `⌘V`, `⌘A`) stay with the panels: they have no accelerator here.

use std::path::PathBuf;

use prism_studio_core::dock::PRESETS;
use prism_studio_core::play::PlayState;

use crate::browser::AssetCmd;
use crate::commands::StudioCommand;
use crate::dock::DockCmd;
use crate::history_ui::HistoryCmd;
use crate::model::Studio;
use crate::scene_model::{Preset, SceneCmd};
use crate::viewport::model::{FrameWhat, ViewportCmd};
use prism_studio_core::dock::Dock;

/// One entry of a menu.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Stable, unique in the bar (`file.save`).
    pub id: String,
    pub title: String,
    /// `Cmd+Shift+N` (muda's spelling), when the entry has a key the window would not see.
    pub key: Option<&'static str>,
    pub cmd: StudioCommand,
}

/// A node of a menu.
#[derive(Clone, Debug)]
pub enum Node {
    Item(Entry),
    Separator,
    Sub { title: String, items: Vec<Node> },
}

/// A top-level menu.
#[derive(Clone, Debug)]
pub struct Menu {
    pub title: &'static str,
    pub items: Vec<Node>,
}

fn item(id: &str, title: &str, key: Option<&'static str>, cmd: StudioCommand) -> Node {
    Node::Item(Entry {
        id: id.into(),
        title: title.into(),
        key,
        cmd,
    })
}

fn sub(title: &str, items: Vec<Node>) -> Node {
    Node::Sub {
        title: title.into(),
        items,
    }
}

/// The Tools menu: what the editor extensions put there (`menu: "Tools/Array…"`; a deeper path is a
/// submenu). Empty when no extension asks for a place.
fn tools_items(ext: &[crate::ext_ui::MenuItem]) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    for m in ext {
        // `Tools/<title>` or `Tools/<group>/<title>`
        let rest: Vec<&String> = m.path.iter().skip(1).collect();
        let cmd = StudioCommand::Ext(crate::ext_ui::ExtCmd::Run {
            ext: m.ext.clone(),
            func: m.func.clone(),
            title: m.title.clone(),
        });
        let leaf = |title: &str| {
            Node::Item(Entry {
                id: m.id.clone(),
                title: title.to_string(),
                key: None,
                cmd: cmd.clone(),
            })
        };
        match rest.as_slice() {
            [] => out.push(leaf(&m.title)),
            [t] => out.push(leaf(t)),
            [group, .., t] => {
                let existing = out.iter_mut().find_map(|n| match n {
                    Node::Sub { title, items } if title == *group => Some(items),
                    _ => None,
                });
                match existing {
                    Some(items) => items.push(leaf(t)),
                    None => out.push(Node::Sub {
                        title: (*group).clone(),
                        items: vec![leaf(t)],
                    }),
                }
            }
        }
    }
    out
}

/// The whole bar. `recents` fills *Open Recent*, `ext` the Tools menu.
pub fn tree(recents: &[(String, PathBuf)], ext: &[crate::ext_ui::MenuItem]) -> Vec<Menu> {
    let mut menus = base_tree(recents);
    let tools = tools_items(ext);
    if !tools.is_empty() {
        let at = menus
            .iter()
            .position(|m| m.title == "Window")
            .unwrap_or(menus.len());
        menus.insert(
            at,
            Menu {
                title: "Tools",
                items: tools,
            },
        );
    }
    menus
}

fn base_tree(recents: &[(String, PathBuf)]) -> Vec<Menu> {
    use Node::Separator as Sep;
    use StudioCommand as C;
    let panel = |id: &str, title: &str, panel: &str| {
        item(id, title, None, C::Dock(DockCmd::Open(panel.to_string())))
    };
    let recent_items: Vec<Node> = if recents.is_empty() {
        vec![item(
            "file.recent.none",
            "No recent projects",
            None,
            C::Settings,
        )]
    } else {
        recents
            .iter()
            .enumerate()
            .map(|(i, (name, path))| {
                item(
                    &format!("file.recent.{i}"),
                    name,
                    None,
                    C::OpenProject(path.clone()),
                )
            })
            .collect()
    };
    vec![
        Menu {
            title: "File",
            items: vec![
                item(
                    "file.new_project",
                    "New Project…",
                    Some("Cmd+Shift+N"),
                    C::NewProjectDialog,
                ),
                item(
                    "file.open_project",
                    "Open Project…",
                    Some("Cmd+O"),
                    C::OpenProjectDialog,
                ),
                sub("Open Recent", recent_items),
                item("file.close_project", "Close Project", None, C::CloseProject),
                Sep,
                sub(
                    "New",
                    vec![
                        item(
                            "file.new.scene",
                            "Scene",
                            None,
                            C::Assets(AssetCmd::NewScene),
                        ),
                        item(
                            "file.new.prefab",
                            "Prefab",
                            None,
                            C::Assets(AssetCmd::NewTyped(crate::browser::NewKind::Prefab)),
                        ),
                        item(
                            "file.new.material",
                            "Material",
                            None,
                            C::Assets(AssetCmd::NewMaterial),
                        ),
                        item(
                            "file.new.folder",
                            "Folder",
                            None,
                            C::Assets(AssetCmd::NewFolder),
                        ),
                    ],
                ),
                Sep,
                item("file.save", "Save", Some("Cmd+S"), C::Save),
                item("file.save_all", "Save All", Some("Alt+Cmd+S"), C::SaveAll),
                item(
                    "file.close_tab",
                    "Close Tab",
                    Some("Cmd+W"),
                    C::CloseDocument(None),
                ),
            ],
        },
        Menu {
            title: "Edit",
            items: vec![
                item("edit.undo", "Undo", None, C::Undo),
                item("edit.redo", "Redo", None, C::Redo),
                item(
                    "edit.undo_project",
                    "Undo (project)",
                    None,
                    C::History(HistoryCmd::UndoProject),
                ),
                item(
                    "edit.redo_project",
                    "Redo (project)",
                    None,
                    C::History(HistoryCmd::RedoProject),
                ),
                panel("edit.history", "History", "studio.history"),
                Sep,
                item(
                    "edit.duplicate",
                    "Duplicate",
                    None,
                    C::Scene(SceneCmd::Duplicate),
                ),
                item("edit.delete", "Delete", None, C::Scene(SceneCmd::Delete)),
                item(
                    "edit.deselect",
                    "Deselect",
                    None,
                    C::Scene(SceneCmd::Deselect),
                ),
            ],
        },
        Menu {
            title: "Scene",
            items: vec![
                sub(
                    "Create",
                    Preset::ALL
                        .iter()
                        .map(|p| {
                            item(
                                &format!("scene.create.{}", p.id()),
                                p.label(),
                                None,
                                C::Scene(SceneCmd::Create {
                                    preset: *p,
                                    parent: None,
                                }),
                            )
                        })
                        .collect(),
                ),
                Sep,
                item(
                    "scene.set_main",
                    "Set as Main Scene",
                    None,
                    C::Assets(AssetCmd::SetMainScene(None)),
                ),
                Sep,
                item(
                    "scene.frame_selected",
                    "Frame Selected",
                    None,
                    C::Viewport(ViewportCmd::Frame(FrameWhat::Selection)),
                ),
                item(
                    "scene.frame_all",
                    "Frame All",
                    None,
                    C::Viewport(ViewportCmd::Frame(FrameWhat::All)),
                ),
            ],
        },
        Menu {
            title: "Assets",
            items: vec![
                item(
                    "assets.new_scene",
                    "New Scene",
                    None,
                    C::Assets(AssetCmd::NewScene),
                ),
                item(
                    "assets.new_prefab",
                    "New Prefab",
                    None,
                    C::Assets(AssetCmd::NewTyped(crate::browser::NewKind::Prefab)),
                ),
                item(
                    "assets.new_material",
                    "New Material",
                    None,
                    C::Assets(AssetCmd::NewMaterial),
                ),
                item(
                    "assets.new_folder",
                    "New Folder",
                    None,
                    C::Assets(AssetCmd::NewFolder),
                ),
            ],
        },
        Menu {
            title: "Build",
            items: vec![
                item("build.build", "Build", Some("Cmd+B"), C::Build),
                item("build.check", "Check", Some("Cmd+Shift+B"), C::Check),
                item("build.cancel", "Cancel", Some("Cmd+Period"), C::CancelBuild),
                item(
                    "build.export",
                    "Export…",
                    None,
                    C::Export(crate::export_ui::ExportCmd::Show),
                ),
                Sep,
                item("build.play", "Play (debug)", Some("Cmd+R"), C::TogglePlay),
                item(
                    "build.play_optimized",
                    "Play optimized (release)",
                    Some("Alt+Shift+Cmd+R"),
                    C::PlayOptimized,
                ),
                item(
                    "build.standalone",
                    "Run Standalone (release)",
                    Some("Alt+Cmd+R"),
                    C::RunStandalone,
                ),
                item("build.restart", "Restart", Some("Cmd+Shift+R"), C::Restart),
                item("build.pause", "Pause", Some("Cmd+Shift+P"), C::Pause),
                item("build.step", "Step", Some("Alt+Cmd+P"), C::Step),
                Sep,
                item(
                    "build.last_good",
                    "Play Last Good Build",
                    None,
                    C::PlayLastGood,
                ),
            ],
        },
        Menu {
            title: "Help",
            items: {
                let mut v = vec![item(
                    "help.tour",
                    "Take the tour",
                    None,
                    C::Welcome(crate::welcome::WelcomeCmd::TourStart),
                )];
                v.push(Sep);
                v.push(sub(
                    "Learn",
                    prism_studio_core::onboarding::learn_links()
                        .into_iter()
                        .map(|l| {
                            item(
                                &format!("help.learn.{}", l.id),
                                l.title,
                                None,
                                C::Welcome(crate::welcome::WelcomeCmd::Learn(l.id.to_string())),
                            )
                        })
                        .collect(),
                ));
                v
            },
        },
        Menu {
            title: "Window",
            items: vec![
                item(
                    "window.left",
                    "Left Dock",
                    Some("Alt+Cmd+1"),
                    C::Dock(DockCmd::Toggle(Dock::Left)),
                ),
                item(
                    "window.bottom",
                    "Bottom Dock",
                    Some("Alt+Cmd+2"),
                    C::Dock(DockCmd::Toggle(Dock::Bottom)),
                ),
                item(
                    "window.right",
                    "Right Dock",
                    Some("Alt+Cmd+3"),
                    C::Dock(DockCmd::Toggle(Dock::Right)),
                ),
                item(
                    "window.focus",
                    "Focus Mode",
                    Some("Alt+Cmd+0"),
                    C::Dock(DockCmd::FocusMode),
                ),
                Sep,
                sub(
                    "Layout",
                    PRESETS
                        .iter()
                        .map(|p| {
                            item(
                                &format!("window.layout.{}", p.to_lowercase().replace(' ', "_")),
                                p,
                                None,
                                C::Dock(DockCmd::Preset((*p).to_string())),
                            )
                        })
                        .collect(),
                ),
                Sep,
                panel("window.hierarchy", "Hierarchy", "studio.hierarchy"),
                panel("window.assets", "Assets", "studio.assets"),
                panel("window.console", "Console", "studio.console"),
                panel("window.build_output", "Build Output", "studio.build"),
                panel("window.problems", "Problems", "studio.problems"),
                panel("window.profiler", "Profiler", "studio.profiler"),
                panel("window.sound", "Sound", "studio.sound"),
                panel("window.economy", "Mercado", "studio.economy"),
                panel("window.secrets", "Segredos", "studio.secrets"),
                panel("window.residents", "Moradores", "studio.residents"),
                panel("window.trama", "Trama", "studio.trama"),
                panel("window.debugger", "Debugger", "studio.debugger"),
                panel("window.repl", "REPL", "studio.repl"),
                panel("window.tests", "Tests", "studio.tests"),
                panel("window.properties", "Properties", "studio.properties"),
                panel("window.document", "Document", "studio.document"),
                panel("window.history", "History", "studio.history"),
                panel("window.marketplace", "Marketplace", "studio.marketplace"),
                panel("window.export", "Export", "studio.export"),
                Sep,
                sub("Prism", prism_menu()),
            ],
        },
    ]
}

/// *Window ▸ Prism*: every Prism tool by name, a group with several pages as a submenu. Choosing
/// one docks it as a tab (the right dock, or the bottom for logs and timelines).
fn prism_menu() -> Vec<Node> {
    let tools = crate::pages::builtin_tools();
    let mut groups: Vec<(String, Vec<crate::pages::Tool>)> = Vec::new();
    for t in tools {
        match groups.iter_mut().find(|(g, _)| *g == t.group) {
            Some((_, v)) => v.push(t),
            None => groups.push((t.group.clone(), vec![t])),
        }
    }
    let entry = |t: &crate::pages::Tool| {
        item(
            &format!("window.prism.{}", t.title.to_lowercase()),
            &t.title,
            None,
            StudioCommand::Dock(DockCmd::Open(t.id.clone())),
        )
    };
    groups
        .into_iter()
        .map(|(g, v)| match v.as_slice() {
            [one] => entry(one),
            _ => sub(&g, v.iter().map(entry).collect()),
        })
        .collect()
}

/// Every entry of the bar, flattened.
pub fn entries(menus: &[Menu]) -> Vec<&Entry> {
    fn walk<'a>(nodes: &'a [Node], out: &mut Vec<&'a Entry>) {
        for n in nodes {
            match n {
                Node::Item(e) => out.push(e),
                Node::Sub { items, .. } => walk(items, out),
                Node::Separator => {}
            }
        }
    }
    let mut out = Vec::new();
    for m in menus {
        walk(&m.items, &mut out);
    }
    out
}

/// Whether an entry can be chosen now.
pub fn enabled(cmd: &StudioCommand, studio: &Studio) -> bool {
    use StudioCommand as C;
    let open = studio.is_open();
    let Some(s) = studio.session() else {
        return matches!(
            cmd,
            C::NewProjectDialog
                | C::OpenProjectDialog
                | C::OpenProject(_)
                | C::Settings
                | C::Quit
                | C::Welcome(_)
        );
    };
    let play = s.play();
    let state = play.state();
    match cmd {
        C::Save | C::CloseDocument(_) => s.docs().active_doc().is_some(),
        C::SaveAll => studio.any_unsaved(),
        C::Build | C::Check => !s.build_running(),
        C::CancelBuild => s.build_running(),
        C::TogglePlay => !matches!(state, PlayState::Stopping),
        C::RunStandalone | C::PlayOptimized => !state.is_active() && !s.build_running(),
        C::Restart => matches!(state, PlayState::Running { .. } | PlayState::Crashed { .. }),
        C::Pause | C::Step => play.can_control(),
        C::PlayLastGood => !state.is_active() && s.last_good_build().is_some(),
        C::Assets(AssetCmd::SetMainScene(None)) => studio.scene.current.is_some(),
        C::Welcome(_) => true,
        C::Undo | C::Redo => open,
        _ => open,
    }
}

/// The title of an entry now (Play says Stop while the game runs, Pause says Resume while paused).
pub fn title(e: &Entry, studio: &Studio) -> String {
    let Some(s) = studio.session() else {
        return e.title.clone();
    };
    match e.cmd {
        StudioCommand::TogglePlay if s.play().state().is_active() => {
            if matches!(s.play().state(), PlayState::Building) {
                "Cancel Play".into()
            } else {
                "Stop".into()
            }
        }
        StudioCommand::Pause if s.play().paused() => "Resume".into(),
        _ => e.title.clone(),
    }
}

/// The recent projects as `(name, path)`.
pub fn recents(studio: &Studio) -> Vec<(String, PathBuf)> {
    studio
        .recents
        .entries()
        .iter()
        .take(10)
        .map(|r| (r.name.clone(), r.path.clone()))
        .collect()
}

#[cfg(target_os = "macos")]
pub use native::NativeMenuPlugin;

#[cfg(not(target_os = "macos"))]
pub struct NativeMenuPlugin;

#[cfg(not(target_os = "macos"))]
impl bevy::prelude::Plugin for NativeMenuPlugin {
    fn build(&self, _app: &mut bevy::prelude::App) {}
}

#[cfg(target_os = "macos")]
mod native {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use bevy::prelude::*;
    use bevy::winit::{EventLoopProxyWrapper, WinitUserEvent};
    use muda::accelerator::Accelerator;
    use muda::{
        Menu as NativeMenu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, SubmenuBuilder,
    };

    use super::{Node, enabled, entries, recents, title, tree};
    use crate::commands::StudioCommand;
    use crate::model::Studio;

    /// The native menu bar of the process (main thread only, hence `NonSend`).
    struct Bar {
        _menu: NativeMenu,
        items: HashMap<String, (MenuItem, StudioCommand, String, bool)>,
        recents: Vec<(String, PathBuf)>,
        ext: Vec<crate::ext_ui::MenuItem>,
    }

    /// The bar, once built (it is not `Send`: a non-send resource).
    #[derive(Default)]
    struct Slot {
        bar: Option<Bar>,
        tried: bool,
    }

    #[derive(Resource, Default, Clone)]
    struct Chosen(Arc<Mutex<Vec<String>>>);

    pub struct NativeMenuPlugin;

    impl Plugin for NativeMenuPlugin {
        fn build(&self, app: &mut App) {
            let chosen = Chosen::default();
            let proxy = app
                .world()
                .get_resource::<EventLoopProxyWrapper>()
                .map(|p| (**p).clone());
            let queue = chosen.0.clone();
            MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
                queue.lock().unwrap_or_else(|p| p.into_inner()).push(e.id.0);
                if let Some(p) = &proxy {
                    let _ = p.send_event(WinitUserEvent::WakeUp);
                }
            }));
            app.insert_resource(chosen)
                .insert_non_send(Slot::default())
                .add_systems(Update, sync);
        }
    }

    fn accel(key: &str) -> Option<Accelerator> {
        key.parse().ok()
    }

    fn make(studio: &Studio) -> Bar {
        let menus = tree(&recents(studio), &studio.ext_menu);
        let menu = NativeMenu::new();
        // The application menu (macOS puts the app's name there).
        let app = Submenu::new("Prism Studio", true);
        let settings = MenuItem::with_id("app.settings", "Settings…", true, accel("Cmd+Comma"));
        let quit = MenuItem::with_id("app.quit", "Quit Prism Studio", true, accel("Cmd+Q"));
        let _ = app.append_items(&[
            &PredefinedMenuItem::about(None, None),
            &PredefinedMenuItem::separator(),
            &settings,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &quit,
        ]);
        let _ = menu.append(&app);
        let mut items = HashMap::new();
        items.insert(
            "app.settings".to_string(),
            (
                settings,
                StudioCommand::Settings,
                "Settings…".to_string(),
                true,
            ),
        );
        items.insert(
            "app.quit".to_string(),
            (
                quit,
                StudioCommand::Quit,
                "Quit Prism Studio".to_string(),
                true,
            ),
        );
        for m in &menus {
            let sm = Submenu::new(m.title, true);
            append(&sm, &m.items, &mut items);
            let _ = menu.append(&sm);
        }
        menu.init_for_nsapp();
        Bar {
            _menu: menu,
            items,
            recents: recents(studio),
            ext: studio.ext_menu.clone(),
        }
    }

    fn append(
        parent: &Submenu,
        nodes: &[Node],
        items: &mut HashMap<String, (MenuItem, StudioCommand, String, bool)>,
    ) {
        for n in nodes {
            match n {
                Node::Separator => {
                    let _ = parent.append(&PredefinedMenuItem::separator());
                }
                Node::Item(e) => {
                    let mi =
                        MenuItem::with_id(e.id.as_str(), &e.title, true, e.key.and_then(accel));
                    let _ = parent.append(&mi);
                    items.insert(e.id.clone(), (mi, e.cmd.clone(), e.title.clone(), true));
                }
                Node::Sub {
                    title,
                    items: inner,
                } => {
                    let sm = SubmenuBuilder::new().text(title.as_str()).build();
                    if let Ok(sm) = sm {
                        append(&sm, inner, items);
                        let _ = parent.append(&sm);
                    }
                }
            }
        }
    }

    /// Builds the bar once the Studio exists, runs what was chosen, keeps enabled states and
    /// titles current, and builds the bar again when the recent projects change.
    fn sync(world: &mut World) {
        let Some(mut slot) = world.remove_non_send::<Slot>() else {
            return;
        };
        sync_slot(world, &mut slot);
        world.insert_non_send(slot);
    }

    fn sync_slot(world: &mut World, slot: &mut Slot) {
        let chosen: Vec<String> = {
            let c = world.resource::<Chosen>();
            std::mem::take(&mut *c.0.lock().unwrap_or_else(|p| p.into_inner()))
        };
        if slot.bar.is_none() && !slot.tried {
            slot.tried = true;
            slot.bar = Some(make(world.resource::<Studio>()));
        }
        let Some(b) = slot.bar.as_mut() else { return };
        for id in chosen {
            if let Some((_, cmd, _, _)) = b.items.get(&id) {
                world.write_message(cmd.clone());
            }
        }
        let studio = world.resource::<Studio>();
        if recents(studio) != b.recents || studio.ext_menu != b.ext {
            slot.bar = Some(make(studio));
            return;
        }
        let menus = tree(&b.recents, &b.ext);
        for e in entries(&menus) {
            if let Some((mi, cmd, shown, on)) = b.items.get_mut(&e.id) {
                let want = enabled(cmd, studio);
                if want != *on {
                    mi.set_enabled(want);
                    *on = want;
                }
                let t = title(e, studio);
                if t != *shown {
                    mi.set_text(&t);
                    *shown = t;
                }
            }
        }
        for id in ["app.settings", "app.quit"] {
            if let Some((mi, cmd, _, on)) = b.items.get_mut(id) {
                let want = enabled(cmd, studio);
                if want != *on {
                    mi.set_enabled(want);
                    *on = want;
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_key_of_the_tree_parses() {
            let menus = tree(&[], &[]);
            for e in entries(&menus) {
                if let Some(k) = e.key {
                    assert!(accel(k).is_some(), "{} has the key {k:?}", e.id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_keys_are_not_shared() {
        let menus = tree(&[("volley".into(), "/x/volley".into())], &[]);
        let all = entries(&menus);
        let mut ids: Vec<&str> = all.iter().map(|e| e.id.as_str()).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "an id is used twice");
        let mut keys: Vec<&str> = all.iter().filter_map(|e| e.key).collect();
        keys.sort();
        let k = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), k, "two entries share a key");
        assert!(all.iter().any(|e| e.id == "file.recent.0"));
    }

    #[test]
    fn the_keys_of_the_key_map_are_all_in_the_menu() {
        // a key the menu does not know would still work, but be invisible: say where it is
        let menus = tree(&[], &[]);
        let have: Vec<&StudioCommand> = entries(&menus).into_iter().map(|e| &e.cmd).collect();
        for (_, cmd) in crate::commands::keymap() {
            assert!(
                have.iter()
                    .any(|c| std::mem::discriminant(*c) == std::mem::discriminant(&cmd)),
                "{cmd:?} has a key but no menu entry"
            );
        }
    }
}
