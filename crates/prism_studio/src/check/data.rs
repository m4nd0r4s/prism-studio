//! The scripted check of data assets (session S9).
//!
//! The real Studio, the real window, driven by the commands the data view and the asset browser
//! send: a base weapon, a child that inherits from it and sets one value, a loadout of a type the
//! Studio does not know. What it shows: the fields' source tags (*Inherited*, *Overridden*,
//! *Default*) from the chain; an edit is one line of the file and one undo step (a drag too); a
//! revert takes the line away; editing the parent reaches the child; where-used (children, users);
//! a loop is refused; a type the registry lacks still edits by what the values are; validation
//! (a wrong shape, an unknown variant and field, a number outside its range) reaches Problems and
//! leaves it when fixed; New data asset (type picker) and New child; the saved diff is the line meant.

use bevy_prism::inspector_core::ErrorLog;
use prism_doc::diff_lines;
use prism_scene::Value;
use prism_scene::resolve::{Source, source_of};
use prism_scene::schema::data_types;
use prism_studio_core::check::Severity;

use super::*;
use crate::data_model::DataCmd;
use crate::details_ui::{DATA_ID, MenuButton, SceneField};

const BASE: &str = "assets/data/weapon_base.data.ron";
const FAST: &str = "assets/data/weapon_fast.data.ron";
const LOADOUT: &str = "assets/data/loadout.data.ron";
const BROKEN: &str = "assets/data/broken.data.ron";
const STRONG: &str = "assets/data/strong.data.ron";
const AXE: &str = "assets/data/axe.data.ron";
const BASE_ASSET: &str = "data/weapon_base.data.ron";
const FAST_ASSET: &str = "data/weapon_fast.data.ron";

const BASE_TEXT: &str = "// The base weapon of the S9 check.\n(\n    version: 1,\n    type: \"WeaponStats\",\n    values: (\n        damage: 10.0,\n        cooldown: 0.8,\n        mode: Burst(3),\n        drop: ( chance: 0.1, count: 2 ),\n    ),\n)\n";
const FAST_TEXT: &str = "// Faster than the base.\n(\n    version: 1,\n    parent: \"data/weapon_base.data.ron\",\n    values: (\n        cooldown: 0.3,\n    ),\n)\n";
const LOADOUT_TEXT: &str = "// A type only the game knows.\n(\n    version: 1,\n    type: \"Loadout\",\n    values: (\n        primary: \"data/weapon_base.data.ron\",\n        slots: 2,\n    ),\n)\n";
const BROKEN_TEXT: &str = "(\n    version: 1,\n    type: \"WeaponStats\",\n    values: (\n        damage: \"ten\",\n        mode: Laser,\n        speed: 3.0,\n        cooldown: 0.5,\n    ),\n)\n";
const STRONG_TEXT: &str =
    "(\n    version: 1,\n    type: \"WeaponStats\",\n    values: ( damage: 500.0 ),\n)\n";

// ---- the game's types (the Studio's registry does not have them: the check adds them) -----------

/// A weapon's numbers: what a designer edits in a data asset.
#[derive(Reflect, Default, Clone)]
#[reflect(Default)]
#[allow(dead_code)]
pub struct WeaponStats {
    /// Hit points a hit takes.
    #[reflect(@std::ops::RangeInclusive::<f32>::new(0.0, 100.0))]
    damage: f32,
    /// Seconds between two shots.
    cooldown: f32,
    mode: FireMode,
    drop: DropRule,
    tint: Color,
    icon: Handle<Image>,
}

#[derive(Reflect, Default, Clone)]
#[allow(dead_code)]
enum FireMode {
    #[default]
    Single,
    Burst(u8),
    Spread {
        width: f32,
    },
}

#[derive(Reflect, Default, Clone)]
#[allow(dead_code)]
struct DropRule {
    chance: f32,
    count: u8,
}

/// Registers the check's game types in the Studio's registry.
pub fn register(app: &mut App) {
    app.register_type::<WeaponStats>()
        .register_type::<FireMode>()
        .register_type::<DropRule>();
}

// ---- helpers ------------------------------------------------------------------------------------

fn f(p: &str) -> Vec<String> {
    p.split('.').map(str::to_string).collect()
}

fn dcmd(w: &mut World, c: DataCmd) {
    w.write_message(StudioCommand::Data(c));
}

fn set(w: &mut World, path: &str, v: Value) {
    dcmd(
        w,
        DataCmd::SetField {
            path: f(path),
            value: v,
            gesture: None,
        },
    );
}

fn view(w: &World) -> crate::data_model::DataView {
    let registry = w.resource::<AppTypeRegistry>().read();
    studio(w)
        .data_view(&registry)
        .expect("a data asset is the active document")
}

fn source(w: &World, path: &str) -> Source {
    let v = view(w);
    source_of(&v.comp.expect("fields").layers, &f(path))
}

fn effective(w: &World, path: &str) -> Option<Value> {
    view(w).comp?.value.at(&f(path)).cloned()
}

fn controls(w: &mut World) -> usize {
    w.query::<&SceneField>()
        .iter(w)
        .filter(|f| f.id == DATA_ID)
        .count()
}

/// Some text on screen starts with `what`.
fn on_screen(w: &mut World, what: &str) -> bool {
    w.query::<&Text>().iter(w).any(|t| t.0.starts_with(what))
}

fn lines(a: &str, b: &str) -> (usize, usize) {
    diff_lines(a, b)
}

fn data_errors(w: &World) -> Vec<String> {
    w.resource::<ErrorLog>()
        .entries()
        .iter()
        .filter(|e| e.owner.starts_with("data "))
        .map(|e| format!("{} | {}", e.owner, e.detail.replace('\n', " ")))
        .collect()
}

fn open(w: &mut World, rel: &str) {
    w.write_message(StudioCommand::OpenDocument {
        rel: rel.into(),
        line: None,
    });
}

/// The document is the active one and shows its data view.
fn is_ready(w: &World, rel: &str) -> bool {
    session(w).docs().active() == Some(rel) && studio(w).view.mode == crate::model::ViewMode::Data
}

#[derive(Resource, Default, Clone)]
struct Memo {
    fast: String,
    base: String,
}

fn memo(w: &World) -> Memo {
    w.get_resource::<Memo>().cloned().unwrap_or_default()
}

fn remember(w: &mut World, g: impl FnOnce(&mut Memo)) {
    let mut m = memo(w);
    g(&mut m);
    w.insert_resource(m);
}

pub fn s9(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    const CS: &[KeyCode] = &[KeyCode::ControlLeft, KeyCode::ShiftLeft];
    let write_root = root.to_path_buf();
    let disk_root = root.to_path_buf();

    // ---- the files ------------------------------------------------------------------------------
    p.act(2, "write the data assets", move |w, _| {
        w.insert_resource(Memo::default());
        let write = |rel: &str, text: &str| {
            let path = write_root.join(rel);
            let _ = fs::create_dir_all(path.parent().unwrap());
            let _ = fs::write(path, text);
        };
        write(BASE, BASE_TEXT);
        write(FAST, FAST_TEXT);
        write(LOADOUT, LOADOUT_TEXT);
    });
    p.until(
        "the library knows the data assets and who uses whom",
        40,
        |w| {
            session(w)
                .with_library(|l| l.get(FAST_ASSET).is_some() && l.used_by(BASE_ASSET).len() >= 2)
                .unwrap_or(false)
        },
    );

    // ---- a child: the fields and where they come from --------------------------------------------
    p.act(2, "open the child", |w, _| open(w, FAST));
    p.until("the child's data view", 10, |w| is_ready(w, FAST));
    p.act(10, "the view reads the chain", |w, r| {
        let v = view(w);
        r.ok(
            v.ty.as_deref() == Some("WeaponStats") && v.known,
            format!(
                "the child has no `type:` and is a WeaponStats from its parent ({:?})",
                v.ty
            ),
        );
        r.ok(
            v.parent.as_deref() == Some(BASE_ASSET) && v.chain == [BASE_ASSET],
            "it names its parent and the chain is the base",
        );
        r.ok(
            source(w, "cooldown") == Source::Overridden,
            "a field the file sets is Overridden",
        );
        r.ok(
            source(w, "damage") == Source::Inherited(BASE_ASSET.into()),
            format!(
                "a field the parent sets is Inherited ({:?})",
                source(w, "damage")
            ),
        );
        r.ok(
            source(w, "tint") == Source::Default,
            "a field nothing sets is Default",
        );
        r.ok(
            effective(w, "damage") == Some(Value::Float(10.0))
                && effective(w, "cooldown") == Some(Value::Float(0.3)),
            "the values the game reads are the merge: the parent's damage, the child's cooldown",
        );
        r.ok(
            effective(w, "drop.count") == Some(Value::Int(2)),
            "a struct is merged field by field (drop.count comes through)",
        );
        let n = controls(w);
        r.ok(n >= 7, format!("the view has the schema's controls ({n})"));
        r.ok(
            on_screen(w, "Inherits from") && on_screen(w, "WeaponStats"),
            "and the header: the type and the parent",
        );
        r.ok(
            v.problems.is_empty(),
            format!("a healthy asset has no problem ({:?})", v.problems.len()),
        );
        let text = doc_text(w, FAST);
        remember(w, |m| m.fast = text);
    });
    p.shot(shots, "data_child");

    // ---- an edit is one line, one undo step ---------------------------------------------------------
    p.act(2, "set an inherited field", |w, _| {
        set(w, "damage", Value::Float(14.0))
    });
    p.act(8, "it is one line", |w, r| {
        let before = memo(w).fast;
        let now = doc_text(w, FAST);
        r.ok(
            lines(&before, &now) == (0, 1) && now.contains("damage: 14.0"),
            format!(
                "overriding an inherited field adds one line ({:?})",
                lines(&before, &now)
            ),
        );
        r.ok(
            source(w, "damage") == Source::Overridden
                && effective(w, "damage") == Some(Value::Float(14.0)),
            "the field is now Overridden",
        );
        r.ok(
            doc_text(w, BASE) == BASE_TEXT || session(w).docs().get(BASE).is_none(),
            "the parent's file is untouched",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "undo", |w, r| {
        r.ok(
            doc_text(w, FAST) == memo(w).fast,
            "one undo puts the file back exactly",
        );
        r.ok(
            source(w, "damage") == Source::Inherited(BASE_ASSET.into()),
            "and the field is Inherited again",
        );
        for (x, last) in [(11.0, false), (12.0, false), (13.0, true)] {
            dcmd(
                w,
                DataCmd::SetField {
                    path: f("damage"),
                    value: Value::Float(x),
                    gesture: Some(last),
                },
            );
        }
    });
    p.act(8, "a drag", |w, r| {
        r.ok(
            doc_text(w, FAST).contains("damage: 13.0"),
            "a drag leaves the last value",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "the drag is one step", |w, r| {
        r.ok(
            doc_text(w, FAST) == memo(w).fast,
            "the whole drag is one undo step",
        );
        set(w, "drop.chance", Value::Float(0.5));
    });
    p.act(8, "a field of a struct", |w, r| {
        r.ok(
            source(w, "drop.chance") == Source::Overridden
                && source(w, "drop.count") == Source::Inherited(BASE_ASSET.into()),
            "inside a struct each field has its own source",
        );
        r.ok(
            doc_text(w, FAST).contains("chance: 0.5") && !doc_text(w, FAST).contains("count"),
            "the file gets the struct with only the field set",
        );
        dcmd(w, DataCmd::Revert(f("drop.chance")));
    });
    p.act(8, "revert", |w, r| {
        r.ok(
            doc_text(w, FAST) == memo(w).fast,
            "Revert takes the line (and the struct it was alone in) away: the file is as it was",
        );
        r.ok(
            source(w, "drop.chance") == Source::Inherited(BASE_ASSET.into()),
            "the field is the parent's again",
        );
        set(w, "damage", Value::Float(20.0));
    });
    p.act(6, "two values set", |w, _| {
        dcmd(w, DataCmd::RevertAll);
    });
    p.act(8, "revert all", |w, r| {
        let a = prism_studio_core::data::read(session(w).docs().get(FAST).expect("doc"))
            .expect("reads");
        r.ok(
            a.sets().is_empty() && a.values == Value::Unit,
            "Revert all empties `values` (every field is the parent's)",
        );
        r.ok(
            effective(w, "cooldown") == Some(Value::Float(0.8)),
            "the child now shows the parent's cooldown",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "undo revert all", |w, r| {
        let a = prism_studio_core::data::read(session(w).docs().get(FAST).expect("doc"))
            .expect("reads");
        r.ok(
            a.sets().len() == 2,
            format!("one undo brings both values back ({})", a.sets().len()),
        );
        w.write_message(StudioCommand::Undo);
    });

    // ---- the parent changes, the child follows ---------------------------------------------------
    p.act(8, "back to the start, then the parent", |w, r| {
        r.ok(
            doc_text(w, FAST) == memo(w).fast,
            "the child is back to its text",
        );
        open(w, BASE);
    });
    p.until("the parent's data view", 10, |w| is_ready(w, BASE));
    p.act(6, "edit the parent", |w, _| {
        let t = doc_text(w, BASE);
        remember(w, |m| m.base = t);
        set(w, "damage", Value::Float(12.0));
    });
    p.act(8, "the child follows", |w, r| {
        r.ok(
            doc_text(w, BASE).contains("damage: 12.0"),
            "the parent's file has the new damage",
        );
        w.write_message(StudioCommand::ActivateDocument(FAST.into()));
    });
    p.until("the child again", 10, |w| is_ready(w, FAST));
    p.act(8, "the child shows the parent's new value", |w, r| {
        r.ok(
            effective(w, "damage") == Some(Value::Float(12.0))
                && source(w, "damage") == Source::Inherited(BASE_ASSET.into()),
            "an edit of the parent (even unsaved) reaches the child's merged value",
        );
        w.write_message(StudioCommand::ActivateDocument(BASE.into()));
    });
    p.until("the parent", 10, |w| is_ready(w, BASE));
    p.act(2, "undo the parent's edit", |w, _| {
        w.write_message(StudioCommand::Undo);
    });

    // ---- where used ---------------------------------------------------------------------------------
    p.act(10, "the parent's view lists who uses it", |w, r| {
        r.ok(
            doc_text(w, BASE) == memo(w).base,
            "the parent is back to its text",
        );
        let v = view(w);
        r.ok(
            v.children == [FAST_ASSET],
            format!("Children: the child inherits from it ({:?})", v.children),
        );
        r.ok(
            v.used_by.iter().any(|u| u.path == "data/loadout.data.ron"),
            "Used by: the loadout names it in a value",
        );
        r.ok(
            v.parent.is_none() && v.chain.is_empty(),
            "a base has no parent",
        );
        r.ok(
            on_screen(w, "Children (1)") && on_screen(w, "Used by (1)"),
            "and the view says so",
        );
    });
    p.shot(shots, "data_base_where_used");

    // ---- a loop is refused ------------------------------------------------------------------------
    p.act(2, "the base cannot inherit from its child", |w, _| {
        dcmd(w, DataCmd::SetParent(Some(FAST_ASSET.into())));
    });
    p.act(8, "refused", |w, r| {
        r.ok(
            doc_text(w, BASE) == memo(w).base && view(w).parent.is_none(),
            "a parent that would make a loop is refused, nothing written",
        );
        w.write_message(StudioCommand::ActivateDocument(FAST.into()));
    });
    p.until("the child, to change its parent", 10, |w| is_ready(w, FAST));
    p.act(2, "no parent", |w, _| dcmd(w, DataCmd::SetParent(None)));
    p.act(8, "the child with no parent", |w, r| {
        let v = view(w);
        r.ok(
            v.parent.is_none()
                && !doc_text(w, FAST).contains("parent:")
                && v.ty.is_none()
                && v.problems.iter().any(|p| p.code == "data/no-type"),
            "taking the parent away removes the line; with no type left the asset says so",
        );
        r.ok(
            source(w, "damage") == Source::Default,
            "its fields lose what the parent gave",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "the parent is back", |w, r| {
        r.ok(
            view(w).parent.as_deref() == Some(BASE_ASSET) && doc_text(w, FAST) == memo(w).fast,
            "one undo brings the parent line back",
        );
    });

    // ---- a type the Studio does not know ---------------------------------------------------------------
    p.act(2, "open the loadout", |w, _| open(w, LOADOUT));
    p.until("the loadout's data view", 10, |w| is_ready(w, LOADOUT));
    p.act(10, "its fields are read from the values", |w, r| {
        let v = view(w);
        r.ok(
            !v.known && v.ty.as_deref() == Some("Loadout") && v.problems.is_empty(),
            "a type the registry lacks is shown as written, and is not a problem",
        );
        r.ok(
            source(w, "slots") == Source::Overridden,
            "its values still carry source tags",
        );
        r.ok(
            on_screen(w, "This Studio does not know the type"),
            "and the view says why the rows are plain",
        );
        set(w, "slots", Value::Int(3));
    });
    p.act(8, "edit by what the value is", |w, r| {
        r.ok(
            doc_text(w, LOADOUT).contains("slots: 3")
                && effective(w, "slots") == Some(Value::Int(3)),
            "a number of an unknown type edits as a number",
        );
        w.write_message(StudioCommand::Undo);
    });

    // ---- validation reaches Problems --------------------------------------------------------------------
    p.act(2, "write a broken asset and one out of range", {
        let root = root.to_path_buf();
        move |w, r| {
            r.ok(
                data_errors(w).is_empty(),
                format!("no data asset is wrong yet ({:?})", data_errors(w)),
            );
            let _ = fs::write(root.join(BROKEN), BROKEN_TEXT);
            let _ = fs::write(root.join(STRONG), STRONG_TEXT);
        }
    });
    p.until("Problems lists the broken asset", 40, |w| {
        data_errors(w)
            .iter()
            .any(|e| e.starts_with("data broken.data.ron"))
    });
    p.act(6, "what Problems says", |w, r| {
        let errs = data_errors(w);
        let has = |code: &str| errs.iter().any(|e| e.contains(code));
        r.ok(
            has("data/wrong-type") && has("data/unknown-variant") && has("data/unknown-field"),
            format!(
                "a string for a number, a variant that does not exist and a field the type lacks are errors ({errs:?})"
            ),
        );
        r.ok(
            !errs.iter().any(|e| e.contains("strong.data.ron")),
            "a number out of its range is a warning: it stays out of the error list",
        );
        let all = {
            let registry = w.resource::<AppTypeRegistry>().read();
            studio(w).compute_data_problems(&registry)
        };
        r.ok(
            all.iter().any(|p| {
                p.code == "data/out-of-range"
                    && p.severity == Severity::Warning
                    && p.file.as_deref() == Some(STRONG)
                    && p.line == Some(4)
            }),
            "the range of damage (0..=100) is checked: a warning, on the line of the value",
        );
        r.ok(
            all.iter()
                .filter(|p| p.file.as_deref() == Some(BROKEN))
                .all(|p| p.line.is_some()),
            "every problem of the file has its line",
        );
        let entry = w
            .resource::<ErrorLog>()
            .entries()
            .iter()
            .find(|e| e.owner.starts_with("data broken"))
            .cloned();
        r.ok(
            entry.is_some_and(|e| e.file.as_deref() == Some(BROKEN) && e.line.is_some()),
            "the entry names the file and the line, as Problems shows it",
        );
        open(w, BROKEN);
    });
    p.until("the broken asset's view", 10, |w| is_ready(w, BROKEN));
    p.act(8, "the view lists them too", |w, r| {
        let v = view(w);
        r.ok(
            v.problems.len() >= 3 && on_screen(w, "line "),
            format!(
                "the data view lists the problems with their lines ({})",
                v.problems.len()
            ),
        );
        set(w, "damage", Value::Float(5.0));
    });
    p.act(4, "fix the rest", |w, _| {
        set(w, "mode", Value::Ident("Single".into()));
    });
    p.act(4, "remove the unknown field", |w, _| {
        dcmd(w, DataCmd::Revert(f("speed")));
    });
    p.until("Problems is clear of the data assets", 40, |w| {
        data_errors(w).is_empty()
    });
    p.act(6, "fixed", |w, r| {
        r.ok(
            view(w).problems.is_empty(),
            "fixing the values clears the data view and Problems",
        );
    });
    p.shot(shots, "data_problems_fixed");

    // ---- New data asset, New child ------------------------------------------------------------------------
    p.act(2, "away from the page", |w, _| {
        w.write_message(InspectorUiCommand::Show(Panel::Materials));
    });
    p.until("the Materials page", 10, |w| {
        page_ready(w, Panel::Materials)
    });
    p.keys(CS, KeyCode::KeyA, 2);
    p.until("the Assets page", 10, |w| page_ready(w, pages::ASSETS));
    p.act(
        4,
        "the New row offers Data, with the registry's types",
        |w, r| {
            acmd(w, AssetCmd::GoTo("data".into()));
            let buttons: Vec<MenuButton> = w.query::<&MenuButton>().iter(w).copied().collect();
            r.ok(
                buttons.contains(&MenuButton::NewData),
                "the asset browser's New row has a Data button (a type menu)",
            );
            let path = {
                let registry = w.resource::<AppTypeRegistry>().read();
                data_types(&registry)
                    .into_iter()
                    .find(|i| i.short == "WeaponStats")
                    .map(|i| i.path)
            };
            r.ok(
                path.is_some(),
                "the type picker lists the game's types (WeaponStats from the registry)",
            );
            r.ok(
                path.as_deref()
                    .and_then(|p| crate::data_ui::type_choice(w, p))
                    .as_deref()
                    == Some("WeaponStats"),
                "a type is written by its short name when no other has it",
            );
            let n = crate::data_ui::type_menu(w).len();
            r.ok(n >= 1, format!("the menu has entries ({n})"));
            acmd(w, AssetCmd::NewData("WeaponStats".into()));
        },
    );
    name_prompt(p, "spear");
    p.keys(&[], KeyCode::Enter, 2);
    {
        let root = disk_root.clone();
        p.act(10, "the new data asset", move |w, r| {
            let text = disk(&root, "assets/data/spear.data.ron");
            let a = prism_scene::data::read(&text);
            r.ok(
                a.as_ref().is_ok_and(|a| {
                    a.ty.as_deref() == Some("WeaponStats")
                        && a.parent.is_none()
                        && a.values == Value::Unit
                }),
                format!(
                    "New data asset writes a file of the chosen type with no values ({text:?})"
                ),
            );
            r.ok(
                disk(&root, "assets/catalog.ron").contains("spear.data.ron"),
                "and tracks it in the catalog",
            );
            r.ok(
                studio(w).browser.selection == ["data/spear.data.ron"],
                "the new asset is selected",
            );
            acmd(w, AssetCmd::NewDataChild(BASE_ASSET.into()));
        });
    }
    name_prompt(p, "axe");
    p.keys(&[], KeyCode::Enter, 2);
    {
        let root = disk_root.clone();
        p.act(10, "the new child", move |w, r| {
            let text = disk(&root, AXE);
            let a = prism_scene::data::read(&text);
            r.ok(
                a.as_ref().is_ok_and(|a| {
                    a.ty.as_deref() == Some("WeaponStats")
                        && a.parent.as_deref() == Some(BASE_ASSET)
                        && a.values == Value::Unit
                }),
                format!(
                    "New child writes a file that inherits from the asset and sets nothing ({text:?})"
                ),
            );
            open(w, AXE);
        });
    }
    p.until("the new child's view", 10, |w| is_ready(w, AXE));
    p.act(10, "its fields are all the parent's", |w, r| {
        let v = view(w);
        r.ok(
            v.parent.as_deref() == Some(BASE_ASSET)
                && v.sets == 0
                && source(w, "damage") == Source::Inherited(BASE_ASSET.into()),
            "a new child sets nothing: every field is Inherited",
        );
    });
    p.shot(shots, "data_new_child");

    // ---- the saved diff ----------------------------------------------------------------------------------
    p.act(2, "edit and save the child", |w, _| {
        open(w, FAST);
    });
    p.until("the child", 10, |w| is_ready(w, FAST));
    p.act(4, "one edit", |w, _| set(w, "cooldown", Value::Float(0.25)));
    p.act(6, "save", |w, _| {
        w.write_message(StudioCommand::Save);
    });
    {
        let root = disk_root.clone();
        p.act(10, "the diff", move |w, r| {
            r.ok(
                lines(FAST_TEXT, &disk(&root, FAST)) == (1, 1),
                format!(
                    "the saved file differs from the original by the one line meant ({:?})",
                    lines(FAST_TEXT, &disk(&root, FAST))
                ),
            );
            r.ok(
                disk(&root, FAST).contains("// Faster than the base."),
                "the comment survives",
            );
            // leave nothing unsaved for what runs next
            w.write_message(StudioCommand::SaveAll);
        });
    }
    p.act(6, "close the data documents", |w, _| {
        for rel in [BASE, FAST, LOADOUT, BROKEN, AXE] {
            w.write_message(StudioCommand::CloseDocument(Some(rel.into())));
        }
    });
    p.act(8, "closed", |w, r| {
        r.ok(
            [BASE, FAST, LOADOUT, BROKEN]
                .iter()
                .all(|rel| session(w).docs().get(rel).is_none()),
            "the data documents close clean",
        );
    });
}
