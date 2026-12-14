//! The scripted check of **U3, the input editor**: a `.input.ron` as a document tab with its action
//! list, search, bindings, Listen, conflicts, dead zone and invert, the live panel, undo, Cmd+S,
//! the rename that follows into the scripts, and that open → save changes nothing.
//!
//! It runs on a copy of Volley (its map, `ship.gobo` and `game.gobo` say `Action::Fire`), and the
//! new-map flow on the fixture project. `PRISM_STUDIO_INPUT_OUT=<dir>` writes Volley's map as the
//! editor left it (the real edit that is committed in the Volley repo).

use bevy::input::ButtonState;
use bevy::input::gamepad::{
    GamepadButton, GamepadConnection, GamepadConnectionEvent, RawGamepadButtonChangedEvent,
    RawGamepadEvent,
};
use bevy::input::mouse::{MouseButton, MouseButtonInput};

use super::*;
#[path = "input_polish.rs"]
mod polish_checks;

use crate::input_editor::model::{InputCmd, Listen, LiveSource};
use crate::input_editor::view::{ActionRow, Banner, ConflictMark, Live, LiveValues};
use prism_studio_core::input_map::{self as im, Binding, InputMap, Kind};
use prism_studio_core::kind::kinds;

const MAP: &str = "assets/input/volley.input.ron";
/// How many actions Volley's map has (the game's and the menus').
const ACTIONS: usize = 8;
const NEW_MAP: &str = "assets/input/pilot.input.ron";

#[derive(Resource)]
struct Orig(String);

#[derive(Resource)]
struct ShipOrig(String);

#[derive(Resource)]
struct Pad(Entity);

fn cmd(w: &mut World, c: InputCmd) {
    w.write_message(StudioCommand::Input(c));
}

fn on_disk(w: &World, rel: &str) -> String {
    session(w)
        .asset_abs(rel.trim_start_matches("assets/"))
        .and_then(|a| fs::read_to_string(a).ok())
        .unwrap_or_default()
}

/// A project file (outside the asset roots too) as it is on disk.
fn project_file(w: &World, rel: &str) -> String {
    let abs = session(w).docs().abs_of(rel);
    fs::read_to_string(abs).unwrap_or_default()
}

fn map(w: &World) -> InputMap {
    InputMap::read(&doc_text(w, MAP)).expect("the map reads")
}

fn action<'a>(m: &'a InputMap, n: &str) -> &'a im::Action {
    &m.actions[m.find(n).unwrap_or_else(|| panic!("no action {n}"))]
}

/// The rows of the action list: name and whether the search shows it.
fn rows(w: &mut World) -> Vec<(String, bool)> {
    let mut q = w.query::<(&ActionRow, &Node)>();
    q.iter(w)
        .map(|(r, n)| (r.name.clone(), n.display != Display::None))
        .collect()
}

fn shown(w: &mut World) -> Vec<String> {
    rows(w)
        .into_iter()
        .filter(|(_, s)| *s)
        .map(|(n, _)| n)
        .collect()
}

fn marks(w: &mut World) -> Vec<(String, Option<usize>)> {
    let mut q = w.query::<&ConflictMark>();
    q.iter(w).map(|m| (m.action.clone(), m.binding)).collect()
}

fn banner(w: &mut World, which: Banner) -> bool {
    let mut q = w.query::<&Banner>();
    q.iter(w).any(|b| *b == which)
}

fn live_text(w: &mut World, name: &str) -> Option<String> {
    let mut q = w.query::<(&Live, &Text)>();
    q.iter(w).find_map(|(l, t)| match l {
        Live::Text(n) if n == name => Some(t.0.clone()),
        _ => None,
    })
}

fn live_dot(w: &mut World, name: &str) -> Option<Color> {
    let mut q = w.query::<(&Live, &BackgroundColor)>();
    q.iter(w).find_map(|(l, c)| match l {
        Live::Dot(n) if n == name => Some(c.0),
        _ => None,
    })
}

fn key(w: &mut World, code: KeyCode, press: bool) {
    chord(w, &[], code, press);
}

fn mouse(w: &mut World, button: MouseButton, press: bool) {
    let window = {
        let mut q = w.query_filtered::<Entity, With<PrimaryWindow>>();
        q.single(w).expect("a window")
    };
    w.write_message(MouseButtonInput {
        button,
        state: if press {
            ButtonState::Pressed
        } else {
            ButtonState::Released
        },
        window,
    });
}

fn undo(w: &mut World) {
    w.write_message(StudioCommand::Undo);
}

fn redo(w: &mut World) {
    w.write_message(StudioCommand::Redo);
}

fn applied(w: &World, rel: &str) -> usize {
    session(w)
        .docs()
        .get(rel)
        .map_or(0, |d| d.history().applied)
}

fn set_read_only(w: &mut World, rel: &str, why: Option<&str>) {
    if let Some(d) = w
        .resource_mut::<Studio>()
        .session
        .as_mut()
        .and_then(|s| s.docs_mut().get_mut(rel))
    {
        d.set_read_only(why.map(String::from));
    }
}

fn doc_text_or_disk(w: &World, rel: &str) -> String {
    let t = doc_text(w, rel);
    if t.is_empty() {
        project_file(w, rel)
    } else {
        t
    }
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

/// The new-map flow on the fixture project: "+ Input map", its kind and icon, and the editor.
pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    p.act(2, "U3: the Assets page, then + Input map", |w, _| {
        w.write_message(InspectorUiCommand::Show(pages::ASSETS));
    });
    p.until("U3: the Assets page", 10, |w| page_ready(w, pages::ASSETS));
    p.act(2, "U3: + Input map", |w, _| {
        acmd(w, AssetCmd::GoTo(String::new()));
        acmd(w, AssetCmd::NewInput);
    });
    name_prompt(p, "pilot");
    p.keys(&[], KeyCode::Enter, 2);
    {
        let root = root.to_path_buf();
        p.act(8, "U3: the new map", move |w, r| {
            let text = disk(&root, NEW_MAP);
            r.ok(
                InputMap::read(&text).is_ok_and(|m| m.actions.is_empty()),
                "+ Input map writes an empty, readable action map",
            );
            let cat = disk(&root, "assets/catalog.ron");
            r.ok(
                cat.contains("pilot.input.ron") && cat.contains("InputMap"),
                "and tracks it in the catalog as an InputMap",
            );
            let k = session(w).with_library(|l| {
                l.files()
                    .get("input/pilot.input.ron")
                    .map(|i| i.kind.clone())
            });
            r.ok(
                k.flatten() == Some(kinds::INPUT_MAP),
                "the library knows it as an input map",
            );
            r.ok(
                crate::browser::kind_name(&kinds::INPUT_MAP) == "Input map"
                    && crate::browser::kind_icon(&kinds::INPUT_MAP)
                        == bevy_prism::inspector::fonts::Icon::Keyboard,
                "the kind has its own name and its own icon",
            );
        });
    }
    p.act(2, "U3: double-click opens the editor", |w, _| {
        acmd(w, AssetCmd::Open("input/pilot.input.ron".into()));
    });
    p.until("U3: the input editor shows the new map", 30, |w| {
        studio(w).input_doc().as_deref() == Some(NEW_MAP)
            && studio(w).view.mode == crate::model::ViewMode::Input
    });
    p.act(
        4,
        "U3: the new map in the editor; Text is one click away",
        |w, r| {
            r.ok(
                rows(w).is_empty(),
                "an empty map has no rows (and the editor says so)",
            );
            w.write_message(StudioCommand::SetViewMode(crate::model::ViewMode::Text));
        },
    );
    p.act(4, "U3: the text view", |w, r| {
        r.ok(
            studio(w).view.mode == crate::model::ViewMode::Text,
            "the Text view is one click away",
        );
        w.write_message(StudioCommand::SetViewMode(crate::model::ViewMode::Input));
        cmd(
            w,
            InputCmd::Add {
                name: "jump".into(),
                kind: Kind::Button,
            },
        );
    });
    p.act(4, "U3: an action added to an empty map", |w, r| {
        let m = InputMap::read(&doc_text(w, NEW_MAP)).expect("reads");
        r.ok(
            m.actions.len() == 1 && m.actions[0].name == "jump",
            "an action can be added to the empty map",
        );
        w.write_message(StudioCommand::Save);
    });
}

/// Everything else, on a copy of Volley.
pub fn on_volley(p: &mut Prog, shots: &Option<PathBuf>, out: Option<PathBuf>) {
    p.act(2, "U3: open Volley's input map", |w, _| {
        w.insert_resource(Orig(on_disk(w, MAP)));
        w.write_message(StudioCommand::OpenDocument {
            rel: MAP.into(),
            line: None,
        });
    });
    p.until("U3: the editor shows Volley's map", 60, |w| {
        studio(w).input_doc().as_deref() == Some(MAP)
            && studio(w).view.mode == crate::model::ViewMode::Input
            && rows(w).len() == ACTIONS
    });
    p.act(
        6,
        "U3: the list, and open → save changes nothing",
        |w, r| {
            let names: Vec<String> = rows(w).into_iter().map(|(n, _)| n).collect();
            r.ok(
                names
                    == [
                        "move", "fire", "restart", "pause", "accept", "back", "ui_up", "ui_down",
                    ],
                format!("the action list is the file's ({names:?})"),
            );
            r.ok(
                !w.resource::<Orig>().0.is_empty(),
                "Volley's map was read from the project",
            );
            w.write_message(StudioCommand::Save);
        },
    );
    p.act(6, "U3: byte for byte", |w, r| {
        r.ok(
            on_disk(w, MAP) == w.resource::<Orig>().0,
            "open and save leave the file byte for byte (comments and layout)",
        );
        r.ok(
            doc_text(w, MAP) == w.resource::<Orig>().0 && applied(w, MAP) == 0,
            "and the document made no edit",
        );
    });
    p.shot(shots, "u3_editor");

    // ---- the search ------------------------------------------------------------------------
    p.act(2, "U3: search by a binding", |w, _| {
        w.resource_mut::<Studio>().input.search = "north".into();
    });
    p.act(4, "U3: only restart matches North", |w, r| {
        let s = shown(w);
        r.ok(
            s == ["restart"],
            format!("searching a binding finds its action ({s:?})"),
        );
        w.resource_mut::<Studio>().input.search = "move".into();
    });
    p.act(4, "U3: search by name", |w, r| {
        let s = shown(w);
        r.ok(s == ["move"], format!("searching a name ({s:?})"));
        w.resource_mut::<Studio>().input.search = String::new();
    });
    p.act(4, "U3: search cleared", |w, r| {
        r.ok(
            shown(w).len() == ACTIONS,
            "an empty search shows every action",
        );
    });

    // ---- add, rename, delete an action -----------------------------------------------------------
    p.act(2, "U3: add an action", |w, _| {
        cmd(
            w,
            InputCmd::Add {
                name: "dash".into(),
                kind: Kind::Vec2,
            },
        );
    });
    p.act(4, "U3: dash is there", |w, r| {
        let m = map(w);
        r.ok(
            m.actions.len() == ACTIONS + 1 && action(&m, "dash").kind == Kind::Vec2,
            "Add makes a Vec2 action",
        );
        r.ok(
            studio(w).input.sel.as_deref() == Some("dash") && rows(w).len() == ACTIONS + 1,
            "it is selected and listed",
        );
        let (added, dropped) = line_diff(&w.resource::<Orig>().0, &doc_text(w, MAP));
        r.ok(
            added.len() == 1 && dropped.is_empty(),
            format!("the edit is one new line ({added:?})"),
        );
        // bad names are refused with a reason
        cmd(
            w,
            InputCmd::Add {
                name: "fire".into(),
                kind: Kind::Button,
            },
        );
        cmd(
            w,
            InputCmd::Add {
                name: "two words".into(),
                kind: Kind::Button,
            },
        );
    });
    p.act(4, "U3: bad names change nothing", |w, r| {
        r.ok(
            map(w).actions.len() == ACTIONS + 1,
            "a duplicate and a name with a space are refused",
        );
        cmd(
            w,
            InputCmd::SetKind {
                action: "dash".into(),
                kind: Kind::Button,
            },
        );
    });
    p.act(4, "U3: kind changed", |w, r| {
        r.ok(
            action(&map(w), "dash").kind == Kind::Button,
            "the kind of an action changes",
        );
        cmd(
            w,
            InputCmd::Rename {
                from: "dash".into(),
                to: "dodge".into(),
            },
        );
    });
    p.act(4, "U3: renamed (no script uses it)", |w, r| {
        r.ok(
            map(w).find("dodge").is_some() && map(w).find("dash").is_none(),
            "Rename changes the name",
        );
        cmd(
            w,
            InputCmd::Delete {
                name: "dodge".into(),
                force: false,
            },
        );
    });
    p.act(4, "U3: deleted; back to the original by undo", |w, r| {
        r.ok(
            map(w).actions.len() == ACTIONS,
            "an action no script uses is deleted at once",
        );
        // every step so far is one undo step: undo them all
        for _ in 0..8 {
            undo(w);
        }
    });
    p.act(6, "U3: undone", |w, r| {
        r.ok(
            doc_text(w, MAP) == w.resource::<Orig>().0,
            "undo takes every step back to the file as it was",
        );
        for _ in 0..8 {
            redo(w);
        }
    });
    p.act(6, "U3: redone", |w, r| {
        r.ok(
            map(w).actions.len() == ACTIONS && map(w).find("dodge").is_none(),
            "redo walks forward again (add, kind, rename, delete)",
        );
        for _ in 0..8 {
            undo(w);
        }
    });
    p.act(4, "U3: back at the start", |w, r| {
        r.ok(
            doc_text(w, MAP) == w.resource::<Orig>().0,
            "undone again: the original text",
        );
    });

    // ---- bindings --------------------------------------------------------------------------------
    p.act(2, "U3: add every kind of binding", |w, _| {
        for (a, b) in [
            ("fire", Binding::Mouse("Left".into())),
            ("fire", Binding::Pad("RightTrigger2".into())),
            ("move", Binding::PadAxis("RightStickX".into())),
            ("pause", Binding::Key("Escape".into())),
            // a binding the kind does not take, a key that is not one, a repeat
            ("fire", Binding::Stick("Left".into())),
            ("fire", Binding::Key("Nope".into())),
            ("fire", Binding::Mouse("Left".into())),
        ] {
            cmd(
                w,
                InputCmd::AddBinding {
                    action: a.into(),
                    binding: b,
                },
            );
        }
    });
    p.act(6, "U3: the bindings are in the file", |w, r| {
        let m = map(w);
        let fire = action(&m, "fire");
        r.ok(
            fire.bindings.contains(&Binding::Mouse("Left".into()))
                && fire
                    .bindings
                    .contains(&Binding::Pad("RightTrigger2".into()))
                && fire.bindings.len() == 4,
            format!("mouse and gamepad buttons bind ({:?})", fire.bindings),
        );
        r.ok(
            action(&m, "move")
                .bindings
                .contains(&Binding::PadAxis("RightStickX".into())),
            "a gamepad axis binds",
        );
        r.ok(
            action(&m, "pause").bindings.len() == 3,
            "a key binds (and the stick on a button, the bad key and the repeat were refused)",
        );
        let t = doc_text(w, MAP);
        r.ok(
            t.contains(
                r#"bindings: [Key("Space"), Pad("South"), Mouse("Left"), Pad("RightTrigger2")]"#,
            ),
            "the list stays on its line, in the file's style",
        );
        r.ok(
            t.starts_with("// Volley's controls"),
            "the header comment is still there",
        );
        cmd(
            w,
            InputCmd::Add {
                name: "aim".into(),
                kind: Kind::Vec2,
            },
        );
    });
    p.act(4, "U3: the WASD composite", |w, _| {
        for (a, b) in [
            (
                "aim",
                Binding::Keys {
                    up: vec!["W".into()],
                    down: vec!["S".into()],
                    left: vec!["A".into()],
                    right: vec!["D".into()],
                },
            ),
            ("aim", Binding::Stick("Left".into())),
            (
                "fire",
                Binding::Keys {
                    up: vec![],
                    down: vec![],
                    left: vec![],
                    right: vec![],
                },
            ),
        ] {
            cmd(
                w,
                InputCmd::AddBinding {
                    action: a.into(),
                    binding: b,
                },
            );
        }
    });
    p.act(4, "U3: composite and stick on a vec2", |w, r| {
        let m = map(w);
        let aim = action(&m, "aim");
        r.ok(
            aim.bindings.len() == 2
                && matches!(&aim.bindings[0], Binding::Keys { up, .. } if up == &["W"]),
            "the WASD composite and the stick bind to a vec2",
        );
        r.ok(
            action(&m, "fire").bindings.len() == 4,
            "the composite is refused on a button",
        );
        cmd(
            w,
            InputCmd::SlotAdd {
                action: "aim".into(),
                index: 0,
                slot: "up".into(),
                key: "ArrowUp".into(),
            },
        );
    });
    p.act(4, "U3: a slot of the composite", |w, r| {
        let m = map(w);
        r.ok(
            matches!(&action(&m, "aim").bindings[0], Binding::Keys { up, .. } if up == &["W", "ArrowUp"]),
            "a key is added to a direction",
        );
        cmd(
            w,
            InputCmd::SlotRemove {
                action: "aim".into(),
                index: 0,
                slot: "up".into(),
                key: "W".into(),
            },
        );
    });
    p.act(4, "U3: a key leaves the direction", |w, r| {
        let m = map(w);
        r.ok(
            matches!(&action(&m, "aim").bindings[0], Binding::Keys { up, .. } if up == &["ArrowUp"]),
            "a key is taken off a direction",
        );
        cmd(
            w,
            InputCmd::RemoveBinding {
                action: "aim".into(),
                index: 1,
            },
        );
    });
    p.act(4, "U3: a binding is removed", |w, r| {
        r.ok(
            action(&map(w), "aim").bindings.len() == 1,
            "a binding is removed",
        );
    });

    // ---- the key field and Listen ------------------------------------------------------------
    p.act(2, "U3: the key field", |w, _| {
        cmd(w, InputCmd::Select(Some("pause".into())));
        w.resource_mut::<Studio>().input.key_text = "F5".into();
    });
    p.act(4, "U3: bind the typed key", |w, _| {
        cmd(w, InputCmd::AddKeyFromField);
    });
    p.act(4, "U3: a typed name that is not a key", |w, _| {
        w.resource_mut::<Studio>().input.key_text = "Nope".into();
    });
    p.act(4, "U3: refused", |w, _| {
        cmd(w, InputCmd::AddKeyFromField);
    });
    p.act(4, "U3: F5 bound, Nope refused", |w, r| {
        let m = map(w);
        let pause = action(&m, "pause");
        r.ok(
            pause.bindings.contains(&Binding::Key("F5".into())) && pause.bindings.len() == 4,
            "a key typed by name binds; a name that is not a key is refused",
        );
        cmd(
            w,
            InputCmd::Listen(Some(Listen {
                action: "restart".into(),
                slot: None,
            })),
        );
    });
    p.act(4, "U3: Listen waits", |w, r| {
        r.ok(
            studio(w).input.listen.is_some(),
            "Listen is waiting for a press",
        );
        key(w, KeyCode::KeyO, true);
    });
    p.until("U3: the key was bound", 10, |w| {
        action(&map(w), "restart")
            .bindings
            .contains(&Binding::Key("O".into()))
    });
    p.act(4, "U3: Listen done (key)", |w, r| {
        key(w, KeyCode::KeyO, false);
        r.ok(
            studio(w).input.listen.is_none(),
            "Listen stops after one binding",
        );
        cmd(
            w,
            InputCmd::Listen(Some(Listen {
                action: "restart".into(),
                slot: None,
            })),
        );
    });
    p.act(4, "U3: Listen for the mouse", |w, _| {
        mouse(w, MouseButton::Right, true);
    });
    p.until("U3: the mouse button was bound", 10, |w| {
        action(&map(w), "restart")
            .bindings
            .contains(&Binding::Mouse("Right".into()))
    });
    p.act(4, "U3: Listen for the gamepad", |w, _| {
        mouse(w, MouseButton::Right, false);
        cmd(
            w,
            InputCmd::Listen(Some(Listen {
                action: "restart".into(),
                slot: None,
            })),
        );
        // a gamepad that is not there is made: the same events the backend sends
        let pad = w.spawn_empty().id();
        w.insert_resource(Pad(pad));
        let ev = GamepadConnectionEvent::new(
            pad,
            GamepadConnection::Connected {
                name: "check pad".into(),
                vendor_id: None,
                product_id: None,
            },
        );
        w.write_message(ev.clone());
        w.write_message(RawGamepadEvent::Connection(ev));
    });
    p.act(6, "U3: the pad presses East", |w, _| {
        let pad = w.resource::<Pad>().0;
        w.write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
            pad,
            GamepadButton::East,
            1.0,
        )));
    });
    p.until("U3: the gamepad button was bound", 10, |w| {
        action(&map(w), "restart")
            .bindings
            .contains(&Binding::Pad("East".into()))
    });
    p.act(4, "U3: Escape cancels Listen", |w, _| {
        cmd(
            w,
            InputCmd::Listen(Some(Listen {
                action: "restart".into(),
                slot: None,
            })),
        );
    });
    p.act(4, "U3: Escape", |w, _| {
        key(w, KeyCode::Escape, true);
    });
    p.act(4, "U3: Escape done", |w, r| {
        key(w, KeyCode::Escape, false);
        r.ok(
            studio(w).input.listen.is_none()
                && !action(&map(w), "restart")
                    .bindings
                    .contains(&Binding::Key("Escape".into())),
            "Escape cancels Listen and binds nothing",
        );
    });
    p.act(4, "U3: Listen into a composite's slot", |w, _| {
        cmd(
            w,
            InputCmd::Listen(Some(Listen {
                action: "aim".into(),
                slot: Some((0, "left".into())),
            })),
        );
    });
    p.act(4, "U3: press J", |w, _| key(w, KeyCode::KeyJ, true));
    p.until("U3: J is in the slot", 10, |w| {
        matches!(&action(&map(w), "aim").bindings[0],
            Binding::Keys { left, .. } if left.contains(&"J".to_string()))
    });
    p.act(4, "U3: slot listened", |w, _| {
        key(w, KeyCode::KeyJ, false);
    });

    // ---- I9: chords (Shift/Ctrl/Alt + key) -------------------------------------------------------
    p.act(2, "I9: a button for the chords", |w, _| {
        cmd(
            w,
            InputCmd::Add {
                name: "dash".into(),
                kind: Kind::Button,
            },
        );
        cmd(w, InputCmd::Select(Some("dash".into())));
        cmd(
            w,
            InputCmd::Listen(Some(Listen {
                action: "dash".into(),
                slot: None,
            })),
        );
    });
    p.act(4, "I9: Shift+K while Listen waits", |w, _| {
        chord(w, &[KeyCode::ShiftLeft], KeyCode::KeyK, true);
    });
    p.until("I9: the chord was bound", 10, |w| {
        action(&map(w), "dash").bindings.contains(&Binding::Chord {
            mods: vec!["Shift".into()],
            key: "K".into(),
        })
    });
    p.act(
        4,
        "I9: chord bound; Shift alone is a key on release",
        |w, r| {
            chord(w, &[KeyCode::ShiftLeft], KeyCode::KeyK, false);
            let m = map(w);
            let dash = action(&m, "dash");
            r.ok(
                dash.bindings.len() == 1 && studio(w).input.listen.is_none(),
                "Shift held with K binds one chord, not Shift and K separately",
            );
            r.ok(
                doc_text(w, MAP).contains("Chord(mods: [\"Shift\"], key: \"K\")"),
                "the file says Chord(mods: [\"Shift\"], key: \"K\")",
            );
            cmd(
                w,
                InputCmd::Listen(Some(Listen {
                    action: "dash".into(),
                    slot: None,
                })),
            );
        },
    );
    p.act(4, "I9: Alt pressed and let go on its own", |w, _| {
        key(w, KeyCode::AltLeft, true);
    });
    p.act(4, "I9: Alt released", |w, _| {
        key(w, KeyCode::AltLeft, false);
    });
    p.until("I9: a lone modifier binds as a key on release", 10, |w| {
        action(&map(w), "dash")
            .bindings
            .contains(&Binding::Key("AltLeft".into()))
    });
    p.act(4, "I9: the field takes Ctrl+Shift+J", |w, _| {
        w.resource_mut::<Studio>().input.key_text = "Ctrl+Shift+J".into();
        cmd(w, InputCmd::AddKeyFromField);
    });
    p.act(4, "I9: typed chord", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "dash").bindings.contains(&Binding::Chord {
                mods: vec!["Shift".into(), "Ctrl".into()],
                key: "J".into(),
            }),
            "Ctrl+Shift+J typed in the field is a chord (modifiers in the file's order)",
        );
        cmd(
            w,
            InputCmd::ChordMod {
                action: "dash".into(),
                index: 0,
                modifier: "Alt".into(),
            },
        );
    });
    p.act(4, "I9: Alt put on the chord", |w, r| {
        let m = map(w);
        r.ok(
            matches!(&action(&m, "dash").bindings[0], Binding::Chord { mods, .. } if mods == &["Shift", "Alt"]),
            "a modifier chip puts Alt on Shift+K",
        );
        cmd(
            w,
            InputCmd::ChordMod {
                action: "dash".into(),
                index: 0,
                modifier: "Shift".into(),
            },
        );
        cmd(
            w,
            InputCmd::ChordMod {
                action: "dash".into(),
                index: 0,
                modifier: "Alt".into(),
            },
        );
    });
    p.act(4, "I9: the last modifier stays", |w, r| {
        let m = map(w);
        r.ok(
            matches!(&action(&m, "dash").bindings[0], Binding::Chord { mods, .. } if mods == &["Alt"]),
            "taking Shift off leaves Alt; taking the last modifier off is refused",
        );
        // Shift+K was Alt+K now: the live preview needs the exact modifier
        key(w, KeyCode::KeyK, true);
        key(w, KeyCode::ShiftLeft, true);
    });
    p.act(6, "I9: Shift+K is not Alt+K", |w, r| {
        r.ok(
            w.resource::<LiveValues>().values.get("dash").map(|v| v.2) == Some(false),
            "the preview wants exactly the chord's modifiers",
        );
        key(w, KeyCode::ShiftLeft, false);
        key(w, KeyCode::AltRight, true);
    });
    p.act(6, "I9: Alt+K", |w, r| {
        r.ok(
            w.resource::<LiveValues>().values.get("dash").map(|v| v.2) == Some(true),
            "Alt (either side) + K drives the chord in the live preview",
        );
        key(w, KeyCode::AltRight, false);
        key(w, KeyCode::KeyK, false);
        cmd(
            w,
            InputCmd::Delete {
                name: "dash".into(),
                force: true,
            },
        );
    });

    // ---- conflicts --------------------------------------------------------------------------------
    p.act(
        2,
        "U3: aim goes (its A and D would be a conflict with move)",
        |w, _| {
            cmd(
                w,
                InputCmd::Delete {
                    name: "aim".into(),
                    force: false,
                },
            );
        },
    );
    p.act(2, "U3: bind Space to two actions", |w, _| {
        cmd(w, InputCmd::Select(Some("restart".into())));
        cmd(
            w,
            InputCmd::AddBinding {
                action: "restart".into(),
                binding: Binding::Key("Space".into()),
            },
        );
    });
    p.act(6, "U3: the conflict is shown", |w, r| {
        let c = im::conflicts(&map(w));
        r.ok(
            c.iter()
                .any(|c| c.label == "Space" && c.actions == ["fire", "restart"]),
            format!("Space is found twice ({c:?})"),
        );
        let m = marks(w);
        r.ok(
            m.contains(&("fire".to_string(), None)) && m.contains(&("restart".to_string(), None)),
            "both actions are marked in the list",
        );
        r.ok(
            m.iter().any(|(a, b)| a == "restart" && b.is_some()),
            "and the binding itself is marked on its row",
        );
        r.ok(
            !m.iter().any(|(a, _)| a == "move"),
            "an action with no shared input is not marked",
        );
        // the same key spelled KeyP and P is one key
        let t = im::set_bindings(&doc_text(w, MAP), 1, &[Binding::Key("KeyP".into())]).unwrap();
        let m2 = InputMap::read(&t).unwrap();
        r.ok(
            im::conflicts(&m2)
                .iter()
                .any(|c| c.actions.contains(&"pause".to_string())),
            "P and KeyP are the same key",
        );
        cmd(
            w,
            InputCmd::RemoveBinding {
                action: "restart".into(),
                index: action(&map(w), "restart").bindings.len() - 1,
            },
        );
    });
    p.act(6, "U3: the conflict is gone", |w, r| {
        r.ok(
            im::conflicts(&map(w)).is_empty(),
            "removing the binding clears the conflict",
        );
        r.ok(marks(w).is_empty(), "and the marks leave the tab");
    });
    // ---- contexts (I5 step 0): a conflict counts inside one context --------------------------------
    p.act(
        2,
        "I5: contexts: Space is fire's and accept's, in two contexts",
        |w, r| {
            let m = map(w);
            r.ok(
                action(&m, "fire").context == "game" && action(&m, "accept").context == "menu",
                "Volley's actions sit in a game and a menu context",
            );
            r.ok(
                action(&m, "accept")
                    .bindings
                    .contains(&Binding::Key("Space".into()))
                    && action(&m, "fire")
                        .bindings
                        .contains(&Binding::Key("Space".into()))
                    && action(&m, "back")
                        .bindings
                        .contains(&Binding::Key("Escape".into())),
                "Space is bound to fire and to accept, Escape to back",
            );
            r.ok(
                im::conflicts(&m).is_empty() && marks(w).is_empty(),
                "and none of it is a conflict",
            );
            r.ok(
                im::contexts(&m) == ["game", "menu"],
                format!(
                    "the map's contexts are game and menu ({:?})",
                    im::contexts(&m)
                ),
            );
            cmd(w, InputCmd::Select(Some("accept".into())));
        },
    );
    p.act(2, "I5: contexts: accept moves into game", |w, r| {
        r.ok(
            studio(w).input.context_text == "menu",
            "the context field shows the action's context",
        );
        cmd(
            w,
            InputCmd::SetContext {
                action: "accept".into(),
                context: "game".into(),
            },
        );
    });
    p.act(6, "I5: contexts: now Space is a conflict, named", |w, r| {
        let c = im::conflicts(&map(w));
        r.ok(
            c.iter().any(|c| {
                c.label == "Space" && c.context == "game" && c.actions == ["fire", "accept"]
            }),
            format!("Space is found twice in the game context ({c:?})"),
        );
        let m = marks(w);
        r.ok(
            m.contains(&("fire".to_string(), None)) && m.contains(&("accept".to_string(), None)),
            "both actions are marked",
        );
        r.ok(
            !m.iter().any(|(a, _)| a == "back"),
            "back is not (it stays in menu)",
        );
    });
    p.act(
        2,
        "I5: contexts: the field sets a new context; undo",
        |w, _| {
            w.resource_mut::<Studio>().input.context_text = "ui".into();
            cmd(w, InputCmd::SetContextFromField);
        },
    );
    p.act(6, "I5: contexts: ui is its own", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "accept").context == "ui",
            "the field's text is the context",
        );
        r.ok(
            im::conflicts(&m).is_empty() && marks(w).is_empty(),
            "no conflict again",
        );
        r.ok(
            doc_text(w, MAP).contains(r#"context: "ui""#),
            "it is written in the file, in the action's line",
        );
        let rejected = im::set_context(&doc_text(w, MAP), 0, "not a name");
        r.ok(rejected.is_err(), "a context name with spaces is refused");
        cmd(
            w,
            InputCmd::SetContext {
                action: "accept".into(),
                context: "menu".into(),
            },
        );
    });
    p.act(6, "I5: contexts: back as it was", |w, r| {
        let m = map(w);
        r.ok(
            action(&m, "accept").context == "menu" && im::conflicts(&m).is_empty(),
            "accept is in menu again",
        );
        r.ok(
            doc_text(w, MAP).matches("context:").count() == 8,
            "every action still has one context line",
        );
    });
    p.shot(shots, "u3_bindings");

    // ---- dead zone and invert -----------------------------------------------------------------------
    p.act(2, "U3: dead zone and invert", |w, _| {
        cmd(
            w,
            InputCmd::SetDeadzone {
                action: "move".into(),
                value: Some(0.3),
            },
        );
        cmd(
            w,
            InputCmd::SetInvert {
                action: "move".into(),
                on: true,
            },
        );
    });
    p.act(6, "U3: the response is in the file", |w, r| {
        let m = map(w);
        let mv = action(&m, "move");
        r.ok(
            mv.deadzone == Some(0.3) && mv.invert,
            format!(
                "dead zone and invert are written ({:?} {})",
                mv.deadzone, mv.invert
            ),
        );
        r.ok(
            doc_text(w, MAP).contains("deadzone: Some(0.3), invert: true"),
            "as fields of the action",
        );
        r.ok(
            im::has_analog(Kind::Axis)
                && im::has_analog(Kind::Vec2)
                && !im::has_analog(Kind::Button),
            "they apply to axes and vec2s, not buttons",
        );
        let mut d = im::Devices::default();
        d.keys.push("KeyD".into());
        let (x, _, _) = im::evaluate(mv, &d);
        r.ok(x == -1.0, "the local evaluation inverts");
        cmd(
            w,
            InputCmd::SetKind {
                action: "move".into(),
                kind: Kind::Button,
            },
        );
    });
    p.act(6, "U3: a button drops them", |w, r| {
        let t = doc_text(w, MAP);
        let m = map(w);
        let mv = action(&m, "move");
        r.ok(
            mv.kind == Kind::Button && mv.deadzone.is_none() && !mv.invert && !t.contains("invert"),
            "making it a button takes the dead zone and invert away",
        );
        r.ok(
            mv.bindings.iter().all(|b| im::fits(Kind::Button, b)),
            "and the bindings a button cannot take",
        );
        undo(w);
    });
    p.act(6, "U3: undo of the kind", |w, r| {
        r.ok(
            action(&map(w), "move").kind == Kind::Axis && action(&map(w), "move").invert,
            "undo brings the axis, its bindings, dead zone and invert back",
        );
    });

    // ---- the live panel, locally ---------------------------------------------------------------------
    p.act(4, "U3: local preview", |w, r| {
        r.ok(
            w.resource::<LiveValues>().source == LiveSource::Local,
            "outside Play the panel previews the Studio's own input",
        );
        key(w, KeyCode::KeyA, true);
    });
    p.act(6, "U3: A held", |w, r| {
        let t = live_text(w, "move");
        r.ok(
            w.resource::<LiveValues>().values.get("move").map(|v| v.0) == Some(1.0),
            format!("A drives the inverted move axis to +1 ({t:?})"),
        );
        r.ok(t.as_deref() == Some("1.00"), "the panel shows the value");
        key(w, KeyCode::Space, true);
    });
    p.act(6, "U3: Space held", |w, r| {
        let on = live_dot(w, "fire");
        let off = live_dot(w, "pause");
        r.ok(
            live_text(w, "fire").as_deref() == Some("down") && on != off,
            format!(
                "a pressed button reads down, with its dot lit ({:?})",
                live_text(w, "fire")
            ),
        );
        key(w, KeyCode::KeyA, false);
        key(w, KeyCode::Space, false);
    });
    p.act(6, "U3: released", |w, r| {
        r.ok(
            live_text(w, "fire").as_deref() == Some("up")
                && live_text(w, "move").as_deref() == Some("0.00"),
            "and goes back when released",
        );
    });
    p.shot(shots, "u3_live");

    // ---- the rename follows into the scripts ----------------------------------------------------------
    p.act(2, "U3: usages before the rename", |w, r| {
        let u = studio(w).input_usages("fire");
        r.ok(
            u.iter().any(|u| u.rel == "scripts/ship.gobo")
                && u.iter().any(|u| u.rel == "scripts/game.gobo"),
            format!(
                "the editor finds the scripts that say Action::Fire ({})",
                u.len()
            ),
        );
        w.insert_resource(ShipOrig(doc_text_or_disk(w, "scripts/ship.gobo")));
        cmd(
            w,
            InputCmd::Rename {
                from: "fire".into(),
                to: "shoot".into(),
            },
        );
    });
    p.act(8, "U3: renamed everywhere", |w, r| {
        let ship = doc_text(w, "scripts/ship.gobo");
        r.ok(
            map(w).find("shoot").is_some() && map(w).find("fire").is_none(),
            "the map says shoot",
        );
        r.ok(
            ship.contains("Action::Shoot") && !ship.contains("Action::Fire"),
            "ship.gobo says Action::Shoot",
        );
        r.ok(
            doc_text(w, "scripts/game.gobo").contains("input::pressed(Action::Shoot)"),
            "game.gobo follows too",
        );
        r.ok(
            studio(w).input.warn.is_none(),
            "nothing is left to warn about",
        );
        undo(w);
    });
    p.act(
        8,
        "U3: one undo takes the map and the scripts back",
        |w, r| {
            r.ok(
                map(w).find("fire").is_some()
                    && doc_text(w, "scripts/ship.gobo").contains("Action::Fire"),
                "one undo restores the map and every script",
            );
            redo(w);
        },
    );
    p.act(8, "U3: redone", |w, r| {
        r.ok(
            doc_text(w, "scripts/ship.gobo").contains("Action::Shoot"),
            "redo renames again, everywhere",
        );
        w.write_message(StudioCommand::Save);
    });
    p.act(10, "U3: Cmd+S saved the map and the scripts", |w, r| {
        r.ok(
            project_file(w, "scripts/ship.gobo").contains("Action::Shoot")
                && project_file(w, "scripts/game.gobo").contains("Action::Shoot"),
            "Save writes the scripts the rename changed",
        );
        r.ok(on_disk(w, MAP).contains(r#"name: "shoot""#), "and the map");
        cmd(
            w,
            InputCmd::Delete {
                name: "pause".into(),
                force: false,
            },
        );
    });
    p.act(6, "U3: a used action warns before it goes", |w, r| {
        r.ok(
            map(w).find("pause").is_some(),
            "deleting an action a script uses does not delete it yet",
        );
        let st = &studio(w).input;
        r.ok(
            st.warn
                .as_ref()
                .is_some_and(|m| m.contains("Action::Pause"))
                && st
                    .usages
                    .iter()
                    .any(|u| u.rel == "scripts/game.gobo" && u.line > 0),
            format!(
                "it lists where the scripts use it ({} places)",
                st.usages.len()
            ),
        );
        r.ok(banner(w, Banner::Warn), "and the tab shows the warning");
        cmd(
            w,
            InputCmd::Delete {
                name: "pause".into(),
                force: true,
            },
        );
    });
    p.act(6, "U3: forced", |w, r| {
        r.ok(
            map(w).find("pause").is_none() && studio(w).input.warn.is_some(),
            "a second go deletes it and keeps the list of what now breaks",
        );
        undo(w);
    });
    p.act(6, "U3: restored", |w, r| {
        r.ok(map(w).find("pause").is_some(), "undo brings it back");
        // a script that cannot be changed: the rename warns instead
        set_read_only(w, "scripts/ship.gobo", Some("the check made it read-only"));
        cmd(
            w,
            InputCmd::Rename {
                from: "shoot".into(),
                to: "fire".into(),
            },
        );
    });
    p.act(
        8,
        "U3: a read-only script is listed, not changed",
        |w, r| {
            r.ok(map(w).find("fire").is_some(), "the map is renamed");
            r.ok(
                doc_text(w, "scripts/ship.gobo").contains("Action::Shoot")
                    && doc_text(w, "scripts/game.gobo").contains("Action::Fire"),
                "the script that cannot be changed keeps its text; the others follow",
            );
            let st = &studio(w).input;
            r.ok(
                st.warn.is_some() && st.usages.iter().any(|u| u.rel == "scripts/ship.gobo"),
                "and the editor warns with its usages",
            );
            set_read_only(w, "scripts/ship.gobo", None);
            undo(w);
        },
    );
    p.act(8, "U3: the rename undone", |w, r| {
        r.ok(
            map(w).find("shoot").is_some() && map(w).find("fire").is_none(),
            "undo of the second rename",
        );
        cmd(
            w,
            InputCmd::Rename {
                from: "shoot".into(),
                to: "fire".into(),
            },
        );
    });
    p.act(8, "U3: and back", |w, r| {
        r.ok(
            doc_text(w, "scripts/ship.gobo").contains("Action::Fire")
                && !doc_text(w, "scripts/ship.gobo").contains("Action::Shoot"),
            "renaming back restores the scripts",
        );
        w.write_message(StudioCommand::Save);
    });
    p.act(8, "U3: Volley's scripts are as they were", |w, r| {
        r.ok(
            project_file(w, "scripts/ship.gobo") == w.resource::<ShipOrig>().0,
            "ship.gobo is byte for byte again",
        );
    });

    polish_checks::polish(p, shots);

    // ---- the real edit ------------------------------------------------------------------------------
    p.act(2, "U3: start from the file as it was", |w, _| {
        // the file as it was before the alternate fire (Volley's repo has that edit now)
        let orig = {
            let o = w.resource::<Orig>().0.clone();
            let m = InputMap::read(&o).expect("reads");
            match m.find("fire") {
                Some(i) => im::set_bindings(
                    &o,
                    i,
                    &[Binding::Key("Space".into()), Binding::Pad("South".into())],
                )
                .expect("edits"),
                None => o,
            }
        };
        w.insert_resource(Orig(orig.clone()));
        if let Some(d) = w
            .resource_mut::<Studio>()
            .session
            .as_mut()
            .and_then(|s| s.docs_mut().get_mut(MAP))
        {
            let _ = d.replace_text(&orig, "Start over");
        }
        cmd(w, InputCmd::Select(Some("fire".into())));
    });
    p.act(
        4,
        "U3: an alternate fire on the pad and the mouse",
        |w, _| {
            for b in [
                Binding::Mouse("Left".into()),
                Binding::Pad("RightTrigger2".into()),
            ] {
                cmd(
                    w,
                    InputCmd::AddBinding {
                        action: "fire".into(),
                        binding: b,
                    },
                );
            }
        },
    );
    p.act(6, "U3: the edit", |w, r| {
        let (added, dropped) = line_diff(&w.resource::<Orig>().0, &doc_text(w, MAP));
        r.ok(
            added.len() == 1 && dropped.len() == 1,
            format!("the real edit changes one line ({added:?} / {dropped:?})"),
        );
        r.ok(
            added.first().is_some_and(|l| {
                l.contains(r#"Mouse("Left")"#) && l.contains(r#"Pad("RightTrigger2")"#)
            }),
            "it is the fire line with the mouse and the second gamepad button",
        );
        w.write_message(StudioCommand::Save);
    });
    p.act(10, "U3: saved", move |w, r| {
        r.ok(
            on_disk(w, MAP) == doc_text(w, MAP) && on_disk(w, MAP) != w.resource::<Orig>().0,
            "Cmd+S writes it",
        );
        r.ok(
            !banner(w, Banner::Notice),
            "no game runs: no restart notice",
        );
        if let Some(dir) = &out {
            let _ = fs::create_dir_all(dir);
            let _ = fs::write(dir.join("volley.input.ron"), on_disk(w, MAP));
        }
    });
}
