//! The scripted check of **I9/6, the array tool**: the panel over the viewport, the live preview's
//! numbers, the click that adds a path point, one undo step per array, and the proof that the tool
//! can make a real level: Volley's **Pincer** (two blocks of 16 enemies, the inner columns
//! armoured) is stripped to four seed enemies and built again with the panel's arrays, and the
//! result must be the same level (same prefabs, places, columns, hit points, ids and names).
//!
//! Runs on a copy of Volley (`i3::open_volley`). `PRISM_STUDIO_ARRAY_OUT=<file>` writes the
//! scene the tool made (the rebuilt level that is committed in the Volley repo).

use bevy::picking::pointer::PointerButton;
use bevy::ui_widgets::{Activate, ValueChange};
use bevy_prism::inspector::widgets::kit::NotesChanged;
use prism_scene::{Scene, Value};
use prism_studio_core::array;
use prism_studio_core::scene::TransformEdit;

use super::viewport::rt;
use super::*;
use crate::array_tool::{
    ArrayCmd, ArrayEnum, ArrayField, ArraySummary, ArrayText, ArrayToggle, Mode,
};
use crate::scene_model::SceneCmd;
use crate::viewport::{Mods, ViewportInput};

const PINCER: &str = "assets/levels/pincer.scene.ron";
const ROWS: u32 = 4;

/// What the original level is, kept to compare the rebuilt one with.
#[derive(Resource)]
struct Want {
    keys: Vec<String>,
    ids: Vec<String>,
    names: Vec<String>,
}

/// How many edits the document had when a step began.
#[derive(Resource)]
struct Mark(usize);

/// The scene text before a step.
#[derive(Resource)]
struct Before(String);

fn acmd(w: &mut World, c: ArrayCmd) {
    w.write_message(StudioCommand::Array(c));
}

fn select(w: &mut World, id: &str, extend: bool) {
    scmd(
        w,
        SceneCmd::Select {
            id: id.into(),
            extend,
            range: false,
        },
    );
}

fn raw(w: &World) -> Scene {
    studio(w).scene.source.clone().expect("the scene is read")
}

fn resolved(w: &World) -> Scene {
    studio(w)
        .scene
        .scene
        .clone()
        .expect("the scene is resolved")
}

fn canon(v: &Value) -> String {
    match v {
        Value::Float(f) => format!("{f:.3}"),
        Value::Int(i) => i.to_string(),
        Value::Tuple(n, items) => format!(
            "{}({})",
            n.clone().unwrap_or_default(),
            items.iter().map(canon).collect::<Vec<_>>().join(",")
        ),
        Value::Struct(n, fields) => format!(
            "{}{{{}}}",
            n.clone().unwrap_or_default(),
            fields
                .iter()
                .map(|(k, v)| format!("{k}:{}", canon(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        other => other.to_ron(),
    }
}

/// The enemies of the formation, each as a text that says what it is (prefab, every override),
/// whatever its id and name.
fn enemies(s: &Scene) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = s
        .entities
        .iter()
        .filter(|e| e.parent.as_deref() == Some("formation"))
        .filter_map(|e| {
            let inst = e.instance.as_ref()?;
            let mut sets: Vec<String> = inst
                .patch
                .sets
                .iter()
                .map(|(a, v)| format!("{a:?}={}", canon(v)))
                .collect();
            sets.sort();
            Some((
                format!("{} {}", inst.of, sets.join(" ")),
                e.id.clone(),
                e.name.clone(),
            ))
        })
        .collect();
    out.sort();
    out
}

fn name_exists(w: &mut World, id: &str) -> bool {
    let mut q = w.query::<&Name>();
    q.iter(w).any(|n| n.as_str() == id)
}

fn field(w: &mut World, f: ArrayField) -> Option<Entity> {
    let mut q = w.query::<(Entity, &ArrayField)>();
    q.iter(w).find(|(_, x)| **x == f).map(|(e, _)| e)
}

/// A number typed or scrubbed in the panel's field.
fn set_num(w: &mut World, f: ArrayField, value: f32) -> bool {
    let Some(e) = field(w, f) else { return false };
    w.trigger(ValueChange {
        source: e,
        value,
        is_final: true,
    });
    true
}

fn apply_button(w: &mut World) -> Option<Entity> {
    let want = StudioCommand::Array(ArrayCmd::Apply);
    let mut q = w.query::<(Entity, &crate::ui::StudioButton)>();
    q.iter(w).find(|(_, b)| b.0 == want).map(|(e, _)| e)
}

fn summary(w: &mut World) -> String {
    let mut q = w.query_filtered::<&Text, With<ArraySummary>>();
    q.iter(w).next().map(|t| t.0.clone()).unwrap_or_default()
}

fn applied_now(w: &World) -> usize {
    session(w)
        .docs()
        .get(PINCER)
        .map_or(0, |d| d.history().applied)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

fn ships(w: &World) -> usize {
    raw(w)
        .entities
        .iter()
        .filter(|e| e.id.starts_with("ship"))
        .count()
}

fn undo(w: &mut World) {
    w.write_message(StudioCommand::Undo);
}

fn redo(w: &mut World) {
    w.write_message(StudioCommand::Redo);
}

/// The whole of I9/6, on a copy of Volley.
pub fn on_volley(p: &mut Prog, shots: &Option<PathBuf>, out: Option<PathBuf>) {
    // ---- the level, stripped to its seeds --------------------------------------------------------
    p.act(2, "I9/6: open Pincer", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: PINCER.into(),
            line: None,
        });
    });
    p.until("Pincer in the viewport", 60, |w| {
        let r = rt(w);
        studio(w).scene.current.as_deref() == Some(PINCER)
            && r.surface
            && r.built_for.as_ref().is_some_and(|b| b.0 == PINCER)
            && !r.by_id.is_empty()
    });
    // the viewport takes the whole window: a panel of 286 px needs a stage wider than the default
    // layout gives it in the small check window
    p.act(2, "I9/6: focus the viewport", |w, _| {
        w.write_message(StudioCommand::Dock(crate::dock::DockCmd::FocusMode));
    });
    p.act(4, "I9/6: the original level, and no selection", |w, r| {
        let s = raw(w);
        let e = enemies(&s);
        r.ok(
            e.len() == 32,
            format!("Pincer has {} enemies (32)", e.len()),
        );
        w.insert_resource(Want {
            keys: e.iter().map(|x| x.0.clone()).collect(),
            ids: e.iter().map(|x| x.1.clone()).collect(),
            names: e.iter().map(|x| x.2.clone()).collect(),
        });
        scmd(w, SceneCmd::Deselect);
        acmd(w, ArrayCmd::Open);
    });
    p.act(
        4,
        "I9/6: nothing selected: the tool does not open",
        |w, r| {
            r.ok(
                !studio(w).array.open && !name_exists(w, "studio.array"),
                "with nothing selected the Array tool says so and stays closed",
            );
            // keep four seeds: the first enemy of each row; the rest is what the arrays will make
            let seeds: Vec<String> = (0..ROWS).map(|r| format!("enemy_{r}_0")).collect();
            let rest: Vec<String> = enemies(&raw(w))
                .into_iter()
                .map(|x| x.1)
                .filter(|id| !seeds.contains(id))
                .collect();
            for (n, id) in rest.iter().enumerate() {
                select(w, id, n > 0);
            }
            scmd(w, SceneCmd::Delete);
        },
    );
    p.act(4, "I9/6: four seeds are left", |w, r| {
        let e = enemies(&raw(w));
        r.ok(e.len() == 4, format!("{} seeds are left (4)", e.len()));
        r.ok(
            raw(w)
                .get("formation")
                .is_some_and(|f| f.component("Formation").is_some()),
            "the formation entity is still there",
        );
        select(w, "enemy_0_0", false);
        acmd(w, ArrayCmd::Open);
    });

    // ---- row 0 through the panel itself ------------------------------------------------------------
    p.until("the panel is up", 20, |w| name_exists(w, "studio.array"));
    p.act(
        4,
        "I9/6: the panel, its defaults and its numbers",
        |w, r| {
            let a = &studio(w).array;
            r.ok(
                a.open && a.entity.as_deref() == Some("enemy_0_0") && a.mode == Mode::Grid,
                "Array opens on the selected enemy, as a grid",
            );
            r.ok(
                summary(w) == "12 in all",
                format!("the default grid says '12 in all' ({})", summary(w)),
            );
            w.insert_resource(Mark(applied_now(w)));
            let ok = set_num(w, ArrayField::Rows, 1.0)
                && set_num(w, ArrayField::Cols, 10.0)
                && set_num(w, ArrayField::Dx, 1.2)
                && set_num(w, ArrayField::Dy, -0.9);
            r.ok(ok, "Rows, Columns and both spacings are number fields");
        },
    );
    p.act(4, "I9/6: the live count follows the numbers", |w, r| {
        let a = &studio(w).array;
        r.ok(
            (a.rows, a.cols) == (1, 10) && near(a.dx, 1.2),
            "typing in the fields sets the tool's numbers",
        );
        let total = a.total();
        r.ok(
            summary(w) == "10 in all",
            format!("the count line follows ({})", summary(w)),
        );
        r.ok(
            total == 10,
            "the preview and Apply share one layout: 10 cells",
        );
        // the numbered field: the switch, then Component.field
        let mut q = w.query_filtered::<Entity, With<ArrayToggle>>();
        let t = q.iter(w).next().expect("the numbering switch");
        w.trigger(ValueChange {
            source: t,
            value: true,
            is_final: true,
        });
    });
    p.until("the numbered field's text field", 20, |w| {
        let mut q = w.query::<&ArrayText>();
        q.iter(w).any(|t| *t == ArrayText::Target)
    });
    p.act(4, "I9/6: Enemy.col, then a picture", |w, r| {
        let mut q = w.query::<(Entity, &ArrayText)>();
        let e = q
            .iter(w)
            .find(|(_, t)| **t == ArrayText::Target)
            .map(|(e, _)| e)
            .expect("the target field");
        w.trigger(NotesChanged {
            entity: e,
            text: "Enemy.col".into(),
        });
        r.ok(
            studio(w).array.number_on,
            "the numbering switch turned the field on",
        );
    });
    p.shot(shots, "i9_array_panel");
    p.act(3, "I9/6: Apply", |w, r| {
        r.ok(
            studio(w).array.numbering().is_some(),
            "Enemy.col reads as a numbered field",
        );
        match apply_button(w) {
            Some(b) => w.trigger(Activate { entity: b }),
            None => r.ok(false, "the Apply button"),
        }
    });
    p.until("row 0 made", 20, |w| enemies(&raw(w)).len() == 13);
    p.act(4, "I9/6: row 0, one undo step", |w, r| {
        let s = raw(w);
        let m = w.resource::<Mark>().0;
        r.ok(
            applied_now(w) == m + 1,
            format!("ten copies were one undo step ({} → {})", m, applied_now(w)),
        );
        let ids: Vec<String> = (0..10).map(|c| format!("enemy_0_{c}")).collect();
        r.ok(
            ids.iter().all(|i| s.get(i).is_some()),
            "ids are numbered like the columns: enemy_0_0 … enemy_0_9",
        );
        r.ok(
            s.get("enemy_0_7").is_some_and(|e| e.name == "Enemy 1.8"),
            "names are 1-based: Enemy 1.8",
        );
        let tr = array::translation_of(&resolved(w), "enemy_0_9");
        r.ok(
            tr.is_some_and(|t| near(t[0], -5.4 + 9.0 * 1.2) && near(t[1], 4.0)),
            format!("the last copy is nine spacings along ({tr:?})"),
        );
        r.ok(
            s.get("enemy_0_3")
                .and_then(|e| e.instance.as_ref())
                .is_some_and(|i| {
                    i.of == "prefabs/enemy_cyan.scene.ron"
                        && i.patch
                            .sets
                            .iter()
                            .any(|(a, v)| format!("{a:?}").contains("col") && canon(v) == "3")
                }),
            "a copy is an instance of the same prefab with its column set (Enemy.col = 3)",
        );
        r.ok(
            studio(w).scene.selection.len() == 10,
            format!("the ten are selected ({})", studio(w).scene.selection.len()),
        );
        r.ok(
            !studio(w).array.open && !name_exists(w, "studio.array"),
            "the panel closes on Apply",
        );
        w.insert_resource(Before(doc_text(w, PINCER)));
        undo(w);
    });
    p.act(4, "I9/6: one undo takes all ten back", |w, r| {
        r.ok(
            enemies(&raw(w)).len() == 4,
            format!("Undo: {} enemies (4)", enemies(&raw(w)).len()),
        );
        redo(w);
    });
    p.act(4, "I9/6: and redo", |w, r| {
        r.ok(
            enemies(&raw(w)).len() == 13 && doc_text(w, PINCER) == w.resource::<Before>().0,
            "Redo: the ten are back, byte for byte",
        );
    });

    // ---- the other three rows ----------------------------------------------------------------------
    for row in 1..ROWS {
        p.act(
            3,
            "I9/6: select the next seed, open the tool",
            move |w, _| {
                select(w, &format!("enemy_{row}_0"), false);
                acmd(w, ArrayCmd::Open);
                acmd(w, ArrayCmd::Set(ArrayField::FirstRow, row as f32));
            },
        );
        p.act(3, "I9/6: apply", move |w, r| {
            r.ok(
                studio(w).array.open
                    && studio(w).array.entity.as_deref() == Some(&format!("enemy_{row}_0")),
                format!("Array is open on row {row}"),
            );
            acmd(w, ArrayCmd::Apply);
        });
        p.until("the row is made", 20, move |w| {
            enemies(&raw(w)).len() == 4 + 9 * (row as usize + 1)
        });
    }

    // ---- the lane between the blocks, the armour ---------------------------------------------------
    p.act(3, "I9/6: delete the lane (columns 4 and 5)", |w, r| {
        r.ok(
            enemies(&raw(w)).len() == 40,
            format!("four rows of ten ({})", enemies(&raw(w)).len()),
        );
        let lane: Vec<String> = (0..ROWS)
            .flat_map(|row| [4, 5].map(|c| format!("enemy_{row}_{c}")))
            .collect();
        for (n, id) in lane.iter().enumerate() {
            select(w, id, n > 0);
        }
        scmd(w, SceneCmd::Delete);
    });
    p.act(3, "I9/6: armour the inner columns (3 and 6)", |w, r| {
        r.ok(
            enemies(&raw(w)).len() == 32,
            format!("two blocks of sixteen ({})", enemies(&raw(w)).len()),
        );
        let inner: Vec<String> = (0..ROWS)
            .flat_map(|row| [3, 6].map(|c| format!("enemy_{row}_{c}")))
            .collect();
        scmd(
            w,
            SceneCmd::SetTransforms {
                label: "Armour".into(),
                edits: inner
                    .iter()
                    .map(|id| TransformEdit {
                        id: id.clone(),
                        translation: None,
                        rotation: None,
                        scale: Some([1.3, 1.3, 1.0]),
                    })
                    .collect(),
            },
        );
        scmd(
            w,
            SceneCmd::SetFieldMany {
                ty: "Enemy".into(),
                path: vec!["hp".into()],
                edits: inner.iter().map(|id| (id.clone(), Value::Int(2))).collect(),
                gesture: None,
                label: "Armour".into(),
            },
        );
    });
    let out2 = out.clone();
    p.act(6, "I9/6: the rebuilt level is Pincer", move |w, r| {
        let want = w.resource::<Want>();
        let got = enemies(&raw(w));
        let keys: Vec<String> = got.iter().map(|x| x.0.clone()).collect();
        let mut ids: Vec<String> = got.iter().map(|x| x.1.clone()).collect();
        let mut names: Vec<String> = got.iter().map(|x| x.2.clone()).collect();
        ids.sort();
        names.sort();
        let (mut wi, mut wn) = (want.ids.clone(), want.names.clone());
        wi.sort();
        wn.sort();
        let diff: Vec<&String> = keys.iter().filter(|k| !want.keys.contains(k)).collect();
        r.ok(
            keys == want.keys,
            format!(
                "every enemy has the prefab, place, column, scale and hit points of the original ({} differ: {:?})",
                diff.len(),
                diff.first()
            ),
        );
        r.ok(ids == wi, "the ids are the original's (enemy_0_0 … enemy_3_9)");
        r.ok(
            names == wn,
            "the names are the original's (Enemy 1.1 … Enemy 4.10)",
        );
        let text = doc_text(w, PINCER);
        r.ok(
            text.contains("flagship: Ref(\"enemy_0_0\")"),
            "the formation's flagship still points at enemy_0_0",
        );
        r.ok(
            raw(w).entities.len() == 32 + 5,
            format!("{} entities in all (37)", raw(w).entities.len()),
        );
        if let Some(path) = &out2 {
            let _ = fs::write(path, &text);
        }
        // the armoured ones really are bigger in the resolved scene
        let rs = resolved(w);
        let big = rs
            .get("enemy_2_3")
            .and_then(|e| e.component("Transform"))
            .is_some_and(|t| canon(&t.value).contains("1.300"));
        r.ok(big, "an armoured enemy is 1.3 times bigger");
    });
    p.shot(shots, "i9_array_pincer");

    // ---- the other shapes, on the ship (an instance), each undone ----------------------------------
    p.act(3, "I9/6: circle: six ships round a centre", |w, _| {
        w.insert_resource(Before(doc_text(w, PINCER)));
        w.insert_resource(Mark(applied_now(w)));
        select(w, "ship", false);
        acmd(w, ArrayCmd::Open);
        acmd(w, ArrayCmd::Set(ArrayField::FirstRow, 0.0));
        acmd(w, ArrayCmd::Set(ArrayField::First, 0.0));
        acmd(w, ArrayCmd::ToggleNumbering);
        acmd(w, ArrayCmd::SetMode(Mode::Circle));
        acmd(w, ArrayCmd::Set(ArrayField::Count, 6.0));
        acmd(w, ArrayCmd::Set(ArrayField::Radius, 2.0));
        acmd(w, ArrayCmd::Set(ArrayField::Start, 90.0));
    });
    p.act(4, "I9/6: circle: a radius, no rows", |w, r| {
        r.ok(
            field(w, ArrayField::Radius).is_some() && field(w, ArrayField::Rows).is_none(),
            "Circle shows the radius and not the grid's rows",
        );
        r.ok(summary(w) == "6 in all", format!("six ({})", summary(w)));
        acmd(w, ArrayCmd::Apply);
    });
    p.until("six ships", 20, |w| ships(w) == 6);
    p.act(4, "I9/6: circle: on the circle, one undo step", |w, r| {
        let rs = resolved(w);
        let centre = [0.0f32, -4.4 - 2.0];
        let mut ok = true;
        let mut n = 0;
        for e in rs
            .entities
            .iter()
            .filter(|e| e.id.starts_with("ship") && !e.id.contains('.'))
        {
            if let Some(t) = array::translation_of(&rs, &e.id) {
                n += 1;
                let d = ((t[0] - centre[0]).powi(2) + (t[1] - centre[1]).powi(2)).sqrt();
                ok &= near(d, 2.0);
            }
        }
        r.ok(
            n == 6 && ok,
            format!("{n} ships, every one 2 from the centre"),
        );
        let m = w.resource::<Mark>().0;
        r.ok(
            applied_now(w) == m + 1,
            format!("one undo step ({} → {})", m, applied_now(w)),
        );
        r.ok(
            raw(w)
                .get("ship_3")
                .and_then(|e| e.instance.as_ref())
                .is_some_and(|i| i.of == "prefabs/ship.scene.ron"),
            "a ship copy is an instance of the ship prefab",
        );
        undo(w);
    });
    p.act(4, "I9/6: circle: undone, then an arc", |w, r| {
        r.ok(
            doc_text(w, PINCER) == w.resource::<Before>().0,
            "Undo leaves the scene byte for byte as it was",
        );
        select(w, "ship", false);
        acmd(w, ArrayCmd::Open);
        acmd(w, ArrayCmd::SetMode(Mode::Arc));
        acmd(w, ArrayCmd::Set(ArrayField::Count, 3.0));
        acmd(w, ArrayCmd::Set(ArrayField::Sweep, 90.0));
    });
    p.act(4, "I9/6: arc: the sweep is a field", |w, r| {
        r.ok(
            field(w, ArrayField::Sweep).is_some(),
            "Arc has a sweep; Circle does not",
        );
        acmd(w, ArrayCmd::Apply);
    });
    p.until("three ships", 20, |w| ships(w) == 3);
    p.act(4, "I9/6: arc: ends where the sweep ends", |w, r| {
        let rs = resolved(w);
        let last = array::translation_of(&rs, "ship_2");
        // centre (-0, -6.4); the entity is at 90°, a quarter turn on is 180°: (-2, -6.4)
        r.ok(
            last.is_some_and(|t| near(t[0], -2.0) && near(t[1], -6.4)),
            format!("the last of the arc is at the end of its sweep ({last:?})"),
        );
        undo(w);
    });

    // ---- a path, by clicks in the viewport ---------------------------------------------------------
    p.act(4, "I9/6: path: Click to add", |w, r| {
        r.ok(
            doc_text(w, PINCER) == w.resource::<Before>().0,
            "undone again",
        );
        select(w, "ship", false);
        acmd(w, ArrayCmd::Open);
        acmd(w, ArrayCmd::SetMode(Mode::Path));
        acmd(w, ArrayCmd::ClearPoints);
        acmd(w, ArrayCmd::TogglePick);
        acmd(w, ArrayCmd::Set(ArrayField::Count, 5.0));
    });
    p.act(
        4,
        "I9/6: path: a click in the viewport is a point",
        |w, r| {
            r.ok(studio(w).array.picking, "'Click to add' is on");
            let centre = rt(w).size.as_vec2() * 0.5;
            w.write_message(ViewportInput::Press {
                pos: centre,
                button: PointerButton::Primary,
                mods: Mods::default(),
            });
        },
    );
    p.act(
        4,
        "I9/6: the click made a point and did not select",
        |w, r| {
            let a = &studio(w).array;
            r.ok(
                a.points.len() == 1 && a.points[0].iter().all(|x| x.is_finite()),
                format!("one point from the click ({:?})", a.points),
            );
            r.ok(
                studio(w).scene.selection == ["ship"],
                "the click did not change the selection",
            );
            r.ok(rt(w).gizmo.is_none(), "and it did not start a gizmo drag");
            // a known path for the numbers: a straight line 4 to the right
            acmd(w, ArrayCmd::ClearPoints);
            acmd(w, ArrayCmd::AddPoint([4.0, 0.0]));
            acmd(w, ArrayCmd::TogglePick);
        },
    );
    p.shot(shots, "i9_array_path");
    p.act(4, "I9/6: path: apply", |w, r| {
        r.ok(!studio(w).array.picking, "'Done' turned the picking off");
        acmd(w, ArrayCmd::Apply);
    });
    p.until("five ships", 20, |w| ships(w) == 5);
    p.act(4, "I9/6: path: evenly spaced along the line", |w, r| {
        let rs = resolved(w);
        let xs: Vec<f32> = (0..5)
            .filter_map(|k| {
                let id = if k == 0 {
                    "ship".to_string()
                } else {
                    format!("ship_{k}")
                };
                array::translation_of(&rs, &id).map(|t| t[0])
            })
            .collect();
        r.ok(
            xs.len() == 5 && xs.iter().enumerate().all(|(k, x)| near(*x, k as f32)),
            format!("x = {xs:?} (0, 1, 2, 3, 4)"),
        );
        undo(w);
    });

    // ---- the ground plane, and a name --------------------------------------------------------------
    p.act(4, "I9/6: XZ plane and a name", |w, r| {
        r.ok(doc_text(w, PINCER) == w.resource::<Before>().0, "undone");
        select(w, "ship", false);
        acmd(w, ArrayCmd::Open);
        acmd(w, ArrayCmd::SetMode(Mode::Grid));
        acmd(w, ArrayCmd::SetPlane(array::Plane::Xz));
        acmd(w, ArrayCmd::Set(ArrayField::Rows, 2.0));
        acmd(w, ArrayCmd::Set(ArrayField::Cols, 2.0));
        acmd(w, ArrayCmd::Set(ArrayField::Dx, 1.0));
        acmd(w, ArrayCmd::Set(ArrayField::Dy, 3.0));
    });
    p.act(4, "I9/6: the name field", |w, r| {
        let mut q = w.query::<(Entity, &ArrayText)>();
        let e = q
            .iter(w)
            .find(|(_, t)| **t == ArrayText::Name)
            .map(|(e, _)| e);
        r.ok(e.is_some(), "the panel has a Name field");
        if let Some(e) = e {
            w.trigger(NotesChanged {
                entity: e,
                text: "Wing".into(),
            });
        }
        let mut q = w.query::<(Entity, &ArrayEnum)>();
        r.ok(
            q.iter(w).filter(|(_, k)| **k == ArrayEnum::Plane).count() == 1,
            "the plane is an enum control",
        );
        acmd(w, ArrayCmd::Apply);
    });
    p.until("four wings", 20, |w| {
        raw(w).entities.iter().any(|e| e.name == "Wing 2.2")
    });
    p.act(
        4,
        "I9/6: XZ: the rows go along Z, the name is Wing",
        |w, r| {
            let rs = resolved(w);
            let s = raw(w);
            let z = array::translation_of(&rs, "wing_1_1");
            r.ok(
                z.is_some_and(|t| near(t[0], 1.0) && near(t[1], -4.4) && near(t[2], 3.0)),
                format!("the last copy: one along X, three along Z, the same height ({z:?})"),
            );
            r.ok(
                s.entities.iter().any(|e| e.name == "Wing 2.2")
                    && s.entities.iter().any(|e| e.name == "Wing 1.1"),
                "the copies are called Wing 1.1 … Wing 2.2",
            );
            undo(w);
        },
    );
    p.act(4, "I9/6: and the scene is as it was", |w, r| {
        r.ok(
            doc_text(w, PINCER) == w.resource::<Before>().0,
            "undone: the rebuilt level again",
        );
        acmd(w, ArrayCmd::Close);
    });
}
