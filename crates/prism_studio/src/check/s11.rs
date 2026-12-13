//! S11 (Script integration I) in the scripted check: a `.gobo` opens in the script editor (a
//! highlight layer that lines up with the text field, diagnostics in the gutter, under the text and
//! in a list, go to), the type table is Details and the Add picker (a behaviour's exports are
//! fields stored in the scene), and `@was` migrates a scene.

use super::*;
use crate::details_ui;
use crate::scene_model::SceneCmd;
use crate::script_ui::{Diagnostics, Gutter, Overlay, ScriptEditor, Squiggles};
use bevy::text::{TextLayoutInfo, TextSpan};
use bevy_prism::inspector_core::ErrorLog;
use prism_scene::Value;

pub(super) const SHIP: &str = "assets/scripts/ship.gobo";
const SCENE: &str = "assets/s11.scene.ron";

pub(super) const SHIP_TEXT: &str = r#"use ecs::{@behaviour, @on}
use bevy::Transform
use editor::{@range, @was}

/// The player's ship.
@behaviour(requires: [Transform])
struct Ship {
    export @range(1, 20) speed: float = 9.0
    export @was("pace") cooldown: float = 0.28
    export mode: Mode = Mode::Calm
    export label: string = "hero"
    var cd: float = 0.0
}

enum Mode {
    Calm,
    @was("Angry") Furious,
}

impl Ship {
    @on(update)
    fn update(var self, dt: float) {
        self.cd = self.cd - dt
    }
}
"#;

pub(super) const HOST: &str = "@component @module(\"bevy\") struct Transform {\n    translation: Vec3 = Vec3::new(0.0, 0.0, 0.0),\n}\n";

const SCENE_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "S11",
    entities: [
        ( id: "a", name: "Ship A", components: { "Transform": (), "ship::Ship": ( speed: 12.0, pace: 0.5, mode: Angry ) } ),
        ( id: "b", name: "Ship B", components: { "Transform": () } ),
    ],
)
"#;

fn view(w: &World) -> &crate::scripts::ScriptsView {
    &studio(w).scripts
}

pub(super) fn errors(w: &World, rel: &str) -> usize {
    view(w).report(rel).map_or(usize::MAX, |r| r.errors())
}

/// The analysis is of the text the document has now.
pub(super) fn current(w: &World, rel: &str) -> bool {
    session(w)
        .docs()
        .get(rel)
        .is_some_and(|d| view(w).revs.get(rel) == Some(&d.revision()))
}

pub(super) fn editor(w: &mut World) -> Option<Entity> {
    w.query::<(Entity, &ScriptEditor)>()
        .iter(w)
        .next()
        .map(|(e, _)| e)
}

/// Replaces the whole text through the text field, as typing does.
fn type_all(w: &mut World, text: &str) {
    let e = editor(w).expect("the script editor");
    let mut t = w.get_mut::<EditableText>(e).expect("a text field");
    t.queue_edit(bevy::text::TextEdit::SelectAll);
    t.queue_edit(bevy::text::TextEdit::Insert(text.into()));
}

fn layer(w: &mut World) -> Option<Entity> {
    w.query::<(Entity, &Overlay)>()
        .iter(w)
        .next()
        .map(|(e, _)| e)
}

pub(super) fn spans(w: &mut World) -> Vec<(String, Color)> {
    let Some(o) = layer(w) else {
        return Vec::new();
    };
    let kids: Vec<Entity> = w
        .get::<Children>(o)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    kids.into_iter()
        .filter_map(|k| Some((w.get::<TextSpan>(k)?.0.clone(), w.get::<TextColor>(k)?.0)))
        .collect()
}

fn goto_rows(w: &mut World) -> Vec<(String, usize, usize)> {
    w.query::<&Clickable>()
        .iter(w)
        .filter_map(|c| match &c.command {
            StudioCommand::ScriptGoto { rel, line, col } => Some((rel.clone(), *line, *col)),
            _ => None,
        })
        .collect()
}

/// The rows that go to a diagnostic (the list also has a row per export of the behaviour).
fn diag_rows(w: &mut World) -> Vec<(String, usize, usize)> {
    let at = |l: usize| l == 23;
    goto_rows(w).into_iter().filter(|r| at(r.1)).collect()
}

fn children_of<T: Component>(w: &mut World) -> usize {
    let e = w.query::<(Entity, &T)>().iter(w).next().map(|(e, _)| e);
    e.and_then(|e| w.get::<Children>(e).map(|c| c.len()))
        .unwrap_or(0)
}

/// The gutter's own children: its numbers and the marks (not the breakpoint click targets, S12).
fn gutter_kids(w: &mut World) -> usize {
    let Some(g) = w
        .query::<(Entity, &Gutter)>()
        .iter(w)
        .next()
        .map(|(e, _)| e)
    else {
        return 0;
    };
    let kids: Vec<Entity> = w
        .get::<Children>(g)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    kids.into_iter()
        .filter(|k| w.get::<Clickable>(*k).is_none())
        .count()
}

pub fn run(p: &mut Prog, root: &Path) {
    let dir = root.to_path_buf();
    p.act(
        2,
        "S11: write the scripts and the scene, open the script",
        move |w, _| {
            let _ = fs::create_dir_all(dir.join("assets/scripts"));
            let _ = fs::write(dir.join("assets/scripts/gobo.toml"), "");
            let _ = fs::write(dir.join("assets/scripts/host.goboi"), HOST);
            let _ = fs::write(dir.join(SHIP), SHIP_TEXT);
            let _ = fs::write(dir.join(SCENE), SCENE_TEXT);
            w.write_message(StudioCommand::OpenDocument {
                rel: SHIP.into(),
                line: None,
            });
        },
    );
    p.until("the script is analysed and its editor is built", 30, |w| {
        studio(w).view.mode == crate::model::ViewMode::Script
            && current(w, SHIP)
            && view(w).table.behaviour("ship::Ship").is_some()
            && w.query::<&Overlay>().iter(w).any(|o| o.built.0 != u64::MAX)
    });
    p.act(
        4,
        "S11: the editor highlights, aligned with the field",
        |w, r| {
            r.ok(
                view(w).root.as_deref() == Some(&*session(w).project().scripts_root()),
                "the script root is the manifest's",
            );
            r.ok(
                errors(w, SHIP) == 0,
                format!(
                    "the script has no error ({:?})",
                    view(w).report(SHIP).map(|r| r.diagnostics.clone())
                ),
            );
            let s = spans(w);
            let colours: std::collections::HashSet<String> =
                s.iter().map(|(_, c)| format!("{c:?}")).collect();
            r.ok(
                s.len() > 20,
                format!("the layer has a span per coloured token ({})", s.len()),
            );
            r.ok(
                colours.len() >= 4,
                format!("it uses at least four colours ({})", colours.len()),
            );
            r.ok(
                s.iter().any(|(t, _)| t == "struct") && s.iter().any(|(t, _)| t == "behaviour"),
                format!("keywords and decorators are spans of their own ({:?})", s.iter().take(14).collect::<Vec<_>>()),
            );
            let joined: String = s.iter().map(|(t, _)| t.as_str()).collect();
            r.ok(joined == SHIP_TEXT, "the spans spell exactly the text");
            // the layer and the field lay the text out the same: every glyph at the same place
            let e = editor(w).expect("the editor");
            let l = layer(w).expect("the layer");
            let glyphs = |w: &World, x: Entity| -> Vec<Vec2> {
                w.get::<TextLayoutInfo>(x)
                    .map(|t| t.glyphs.iter().map(|g| g.position).collect())
                    .unwrap_or_default()
            };
            let (a, b) = (glyphs(w, e), glyphs(w, l));
            let worst = a
                .iter()
                .zip(&b)
                .map(|(p, q)| (*p - *q).abs().max_element())
                .fold(0.0f32, f32::max);
            r.ok(
                !a.is_empty() && a.len() == b.len() && worst <= 1.0,
                format!(
                    "the highlight lays out every glyph where the field does ({} vs {} glyphs, worst {worst}px; {:?} vs {:?})",
                    a.len(),
                    b.len(),
                    &a[..3.min(a.len())],
                    &b[..3.min(b.len())]
                ),
            );
            r.ok(
                children_of::<Squiggles>(w) == 4 && diag_rows(w).is_empty(),
                format!("an underline per warning (never-read exports) and no error row for a clean script ({} {:?} {:?})", children_of::<Squiggles>(w), diag_rows(w), view(w).report(SHIP).map(|r| r.diagnostics.clone())),
            );
        },
    );

    // ---- diagnostics ---------------------------------------------------------------------------
    p.act(2, "S11: break the script by typing", |w, _| {
        let broken = SHIP_TEXT.replace("self.cd - dt", "self.cd - dtt");
        type_all(w, &broken);
    });
    p.until("the error arrives", 20, |w| {
        current(w, SHIP) && errors(w, SHIP) == 1 && !diag_rows(w).is_empty()
    });
    p.act(
        6,
        "S11: the error is in the gutter, under the text, in the list and in Problems",
        |w, r| {
            let d = view(w).report(SHIP).unwrap().diagnostics[0].clone();
            r.ok(
                d.line == 23 && d.message.contains("dtt"),
                format!(
                    "the diagnostic is on line 23 ({}:{} {})",
                    d.line, d.col, d.message
                ),
            );
            r.ok(
                session(w).docs().get(SHIP).is_some_and(|d| d.is_dirty()),
                "typing made the document dirty",
            );
            let kids = gutter_kids(w);
            r.ok(
                kids == 2,
                format!("the gutter has its numbers and one mark ({kids})"),
            );
            let un = children_of::<Squiggles>(w);
            r.ok(un == 1, format!("one underline ({un})"));
            r.ok(
                children_of::<Diagnostics>(w) == 2,
                "the list has the status line and the row",
            );
            r.ok(
                w.query::<&Text>()
                    .iter(w)
                    .any(|t| t.0 == "1 error, 0 warnings"),
                "the status line counts it",
            );
            let owned = w
                .resource::<ErrorLog>()
                .entries()
                .iter()
                .filter(|e| e.owner == "script ship.gobo")
                .map(|e| (e.file.clone(), e.line))
                .collect::<Vec<_>>();
            r.ok(
                owned == [(Some(SHIP.to_string()), Some(23))],
                format!("Problems has it with its file and line ({owned:?})"),
            );
            // the rows go to the place: send what a click sends
            let (rel, line, col) = diag_rows(w).remove(0);
            w.write_message(StudioCommand::ScriptGoto { rel, line, col });
        },
    );
    p.until("the caret is moved", 10, |w| studio(w).view.goto.is_none());
    p.act(6, "S11: go to put the caret on the error", |w, r| {
        let d = view(w).report(SHIP).unwrap().diagnostics[0].clone();
        let at = crate::script_ui::caret(w, SHIP);
        r.ok(
            at == Some(d.start),
            format!("the caret is at the error ({at:?} vs {})", d.start),
        );
        let focus = w.resource::<bevy::input_focus::InputFocus>().get();
        r.ok(focus == editor(w), "and the editor has the focus");
    });

    // ---- the repair, and go to definition -------------------------------------------------------
    p.act(2, "S11: fix it by typing", |w, _| type_all(w, SHIP_TEXT));
    p.until("the error is gone", 20, |w| {
        current(w, SHIP) && errors(w, SHIP) == 0
    });
    p.act(4, "S11: the problem and the list are gone", |w, r| {
        let owned = w
            .resource::<ErrorLog>()
            .entries()
            .iter()
            .filter(|e| e.owner.starts_with("script "))
            .count();
        r.ok(
            owned == 0,
            format!("Problems has no script error ({owned})"),
        );
        r.ok(diag_rows(w).is_empty(), "no diagnostic row");
        // the caret on `Mode` in `export mode: Mode`
        let at = SHIP_TEXT.find("mode: Mode").unwrap() + 7;
        let (line, _) = prism_studio_core::script::line_col(SHIP_TEXT, at);
        let col = at - SHIP_TEXT[..at].rfind('\n').map_or(0, |i| i + 1);
        let e = editor(w).expect("the editor");
        let mut t = w.get_mut::<EditableText>(e).unwrap();
        t.queue_edit(bevy::text::TextEdit::TextStart(false));
        for _ in 1..line {
            t.queue_edit(bevy::text::TextEdit::Down(false));
        }
        for _ in 0..col {
            t.queue_edit(bevy::text::TextEdit::Right(false));
        }
    });
    p.act(
        4,
        "S11: F12 asks for the definition under the caret",
        |w, r| {
            let at = crate::script_ui::caret(w, SHIP);
            r.ok(
                at == Some(SHIP_TEXT.find("mode: Mode").unwrap() + 7),
                format!("the caret is on `Mode` ({at:?})"),
            );
            r.ok(
                crate::script_ui::definition(w, SHIP).is_some(),
                "the host finds the enum",
            );
        },
    );
    p.until("the editor goes to the enum", 10, |w| {
        studio(w).view.goto.is_none()
    });
    p.act(4, "S11: the caret is on the declaration", |w, r| {
        let want = SHIP_TEXT.find("enum Mode").unwrap() + 5;
        let at = crate::script_ui::caret(w, SHIP);
        r.ok(
            at == Some(want),
            format!("the caret is on the name of `enum Mode` ({at:?} vs {want})"),
        );
    });

    // ---- the type table is Details and the Add picker -----------------------------------------------
    p.act(2, "S11: save the script, open the scene", |w, _| {
        w.write_message(StudioCommand::Save);
        w.write_message(StudioCommand::OpenDocument {
            rel: SCENE.into(),
            line: None,
        });
    });
    p.until("the scene is shown", 20, |w| {
        studio(w).scene.current.as_deref() == Some(SCENE)
            && studio(w)
                .scene
                .scene
                .as_ref()
                .is_some_and(|s| s.get("b").is_some())
    });
    p.act(
        4,
        "S11: the script is saved; the table is in the Add picker",
        |w, r| {
            r.ok(
                fs::read_to_string(session(w).docs().abs_of(SHIP)).unwrap() == SHIP_TEXT,
                "the script's file is the text",
            );
            r.ok(
                !session(w).docs().get(SHIP).is_some_and(|d| d.is_dirty()),
                "and it is not dirty",
            );
            let t = &view(w).table;
            let b = t.behaviour("ship::Ship").expect("the behaviour");
            r.ok(
                b.exports().map(|f| f.name.as_str()).collect::<Vec<_>>()
                    == ["speed", "cooldown", "mode", "label"],
                "the table lists the exports, not the `var`s",
            );
            let es = details_ui::picker_entries(w);
            let e = es.iter().find(|e| e.path == "ship::Ship");
            r.ok(
                e.is_some_and(|e| {
                    e.category == "Scripts"
                        && e.short == "Ship"
                        && e.doc.as_deref() == Some("The player's ship.")
                }),
                format!(
                    "Add Component lists it under Scripts with its doc ({:?})",
                    e.map(|e| (&e.category, &e.doc))
                ),
            );
            r.ok(
                es.iter().filter(|e| e.short == "Ship").count() == 1,
                "and only once (the scene's own `ship::Ship` is not a second game type)",
            );
            select(w, "a");
        },
    );
    p.act(6, "S11: Details draws the exports as fields", |w, r| {
        let v = details_ui::view(w).expect("Details");
        let c = v
            .comps
            .iter()
            .find(|c| c.key == "ship::Ship")
            .expect("the behaviour");
        r.ok(c.short == "Ship", "the section is titled `Ship`");
        match &c.ty {
            Ok(prism_scene::schema::Ty::Struct { fields, .. }) => {
                let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                r.ok(
                    names == ["speed", "cooldown", "mode", "label"],
                    format!("its fields are the exports ({names:?})"),
                );
                r.ok(
                    fields[0].range == Some((1.0, 20.0)),
                    "`@range(1, 20)` is the field's range",
                );
                r.ok(
                    matches!(fields[2].ty, prism_scene::schema::Ty::Enum { .. }),
                    "an enum export is a dropdown",
                );
            }
            other => r.ok(false, format!("a struct schema, got {other:?}")),
        }
        r.ok(
            c.docs
                .as_deref()
                .is_some_and(|d| d.contains("Requires Transform.")),
            format!("the docs name what it requires ({:?})", c.docs),
        );
        r.ok(
            c.default.as_ref().and_then(|d| d.field("speed")) == Some(&Value::Float(9.0)),
            "the default of `speed` is the script's",
        );
        let menu = details_ui::component_menu(w, "ship::Ship");
        let ids = menu
            .iter()
            .filter_map(|m| match m {
                bevy_prism::inspector::widgets::kit::MenuItem::Entry(e) => Some(e.id.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>();
        r.ok(
            ids.iter().any(|i| i == "edit_script"),
            "the section menu has Edit script",
        );
        // Edit script opens the tab at the declaration
        details_ui::component_choice(w, "ship::Ship", "edit_script");
    });
    p.until(
        "Edit script opened the script at its declaration",
        10,
        |w| studio(w).view.goto.is_none() && session(w).docs().active() == Some(SHIP),
    );
    p.act(4, "S11: the caret is on `struct Ship`", |w, r| {
        let want = SHIP_TEXT.find("struct Ship").unwrap();
        let at = crate::script_ui::caret(w, SHIP);
        r.ok(
            at == Some(want),
            format!("Edit script put the caret on the declaration ({at:?} vs {want})"),
        );
        w.write_message(StudioCommand::OpenDocument {
            rel: SCENE.into(),
            line: None,
        });
    });
    p.until("the scene is back", 20, |w| {
        studio(w).scene.current.as_deref() == Some(SCENE)
    });
    p.act(4, "S11: add the behaviour to B", |w, _| {
        select(w, "b");
        let (ty, value) = details_ui::add_choice(w, "ship::Ship").expect("the entry");
        scmd(
            w,
            SceneCmd::AddComponentTo {
                ids: vec!["b".into()],
                ty,
                value,
            },
        );
    });
    p.act(6, "S11: the scene stores only what differs", |w, r| {
        let t = scene_text(w);
        r.ok(
            t.contains("\"ship::Ship\": ()") || t.contains("\"ship::Ship\": ( )"),
            format!("B has the behaviour with no override\n{t}"),
        );
        scmd(
            w,
            SceneCmd::SetField {
                id: "b".into(),
                ty: "ship::Ship".into(),
                path: vec!["speed".into()],
                value: Value::Float(15.5),
                gesture: None,
            },
        );
    });
    p.act(6, "S11: the edit is one field of the file", |w, r| {
        let t = scene_text(w);
        r.ok(
            t.contains("speed: 15.5"),
            format!("the field is in the file\n{t}"),
        );
        r.ok(!t.contains("cooldown: 0.28"), "defaults are not written");
        let v = details_ui::view(w).expect("Details");
        let c = v.comps.iter().find(|c| c.key == "ship::Ship").unwrap();
        r.ok(
            c.value.field("speed") == Some(&Value::Float(15.5)),
            "Details shows it",
        );
    });

    // ---- `@was`: a scene written with the old names ------------------------------------------------
    p.act(
        4,
        "S11: the scene names `pace` and `Angry`, which the script renamed",
        |w, r| {
            let pending = studio(w).pending_migrations();
            r.ok(
                pending == [(SCENE.to_string(), 2)],
                format!("two renames are pending in the scene ({pending:?})"),
            );
            r.ok(
                scene_text(w).contains("pace: 0.5"),
                "the file still says `pace`",
            );
        },
    );
    p.palette(
        "Migrate scenes to renamed",
        "studio.scripts.migrate",
        |w, r| {
            let t = doc_text(w, SCENE);
            r.ok(
                t.contains("cooldown: 0.5")
                    && t.contains("mode: Furious")
                    && !t.contains("pace")
                    && !t.contains("Angry"),
                format!("the scene reads with the new names\n{t}"),
            );
            r.ok(
                t.contains("speed: 12.0") && t.contains("speed: 15.5"),
                "nothing else changed",
            );
            r.ok(
                session(w).docs().get(SCENE).is_some_and(|d| d.is_dirty()),
                "the scene is dirty: nothing is saved behind the user's back",
            );
            r.ok(
                studio(w).pending_migrations().is_empty(),
                "nothing is pending any more",
            );
            r.ok(
                session(w)
                    .docs()
                    .get(SCENE)
                    .and_then(|d| d.undo_label().map(str::to_string))
                    .as_deref()
                    == Some("Migrate scripts (@was)"),
                "it is one undo step with a name",
            );
            r.ok(
                details_ui::view(w).is_some(),
                "Details still reads the scene",
            );
        },
    );
    p.act(2, "S11: undo restores the old text", |w, r| {
        let ok = w
            .resource_mut::<Studio>()
            .into_inner()
            .session
            .as_mut()
            .expect("a project")
            .docs_mut()
            .get_mut(SCENE)
            .is_some_and(|d| d.undo());
        r.ok(ok, "the step can be undone");
        let t = doc_text(w, SCENE);
        r.ok(
            t.contains("pace: 0.5") && t.contains("Angry"),
            "the old names are back",
        );
    });
    p.act(2, "S11: leave nothing dirty", |w, _| {
        w.write_message(StudioCommand::Save);
    });
}
