//! The scripted check of **I6, reference fields** (Unity-style object fields): what Details draws
//! for a property that points at an asset or an entity, its picker, the drag and drop onto it, the
//! undo of every change, a missing target, the fixed stray quote of `DynamicMaterial3d`, and the
//! Gobo exports of type `Entity` and `Asset<Kind>` on a copy of Volley.

use bevy::picking::backend::HitData;
use bevy::picking::events::{
    Pointer, PointerClick, PointerDragDrop, PointerDragEnter, PointerDragLeave,
};
use bevy::picking::pointer::PointerButton;
use bevy::picking::pointer::{Location, PointerId};
use bevy::ui_widgets::Activate;
use bevy_prism::inspector::widgets::kit::{MenuChosen, menu};

use super::*;
use crate::details_ui::{FieldKind, SceneField};
use crate::refs::{self, RefClear, RefField, RefHot, RefKind, RefPick};
use crate::scene_model::SceneCmd;

const I6: &str = "assets/i6.scene.ron";

const I6_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "I6",
    entities: [
        ( id: "hero", name: "Hero", components: { "Sprite": ( image: "textures/moss.png" ), "DynamicMaterial3d": "materials/rock.mat.ron" } ),
        ( id: "lost", name: "Lost", components: { "Sprite": ( image: "textures/gone.png" ) } ),
        ( id: "pal", name: "Pal" ),
    ],
)
"#;

/// A mouse pointer on the primary window, for the events a check triggers.
fn pointer(w: &mut World) -> Pointer {
    let primary = w
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(w)
        .unwrap();
    let target = bevy::camera::NormalizedRenderTarget::Window(
        bevy::window::WindowRef::Primary
            .normalize(Some(primary))
            .unwrap(),
    );
    Pointer::new(
        PointerId::Mouse,
        Location {
            target,
            position: Vec2::ZERO,
        },
    )
}

fn hit() -> HitData {
    HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
}

fn enter(w: &mut World, field: Entity) {
    let pointer = pointer(w);
    w.trigger(PointerDragEnter {
        entity: field,
        pointer,
        button: PointerButton::Primary,
        dragged: Entity::PLACEHOLDER,
        hit: hit(),
    });
}

fn leave(w: &mut World, field: Entity) {
    let pointer = pointer(w);
    w.trigger(PointerDragLeave {
        entity: field,
        pointer,
        button: PointerButton::Primary,
        dragged: Entity::PLACEHOLDER,
        hit: hit(),
    });
}

fn drop_on(w: &mut World, field: Entity) {
    let pointer = pointer(w);
    w.trigger(PointerDragDrop {
        entity: field,
        pointer,
        button: PointerButton::Primary,
        dropped: Entity::PLACEHOLDER,
        hit: hit(),
    });
}

fn click(w: &mut World, chip: Entity, count: u8) {
    let pointer = pointer(w);
    w.trigger(PointerClick {
        entity: chip,
        pointer,
        button: PointerButton::Primary,
        hit: hit(),
        duration: Duration::from_millis(50),
        count,
    });
}

/// Every reference field now on screen: `(entity, field, what it edits)`.
fn fields(w: &mut World) -> Vec<(Entity, RefField, SceneField)> {
    w.query::<(Entity, &RefField, &SceneField)>()
        .iter(w)
        .map(|(e, r, s)| (e, r.clone(), s.clone()))
        .collect()
}

/// The reference field of `comp`'s `field` (the last path element, or `None` for a newtype).
fn field_of(w: &mut World, comp: &str, field: Option<&str>) -> Option<(Entity, RefField)> {
    fields(w).into_iter().find_map(|(e, r, s)| {
        (s.comp.ends_with(comp) && s.path.last().map(String::as_str) == field).then_some((e, r))
    })
}

/// Every text under `e`.
fn texts_under(w: &World, e: Entity) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![e];
    while let Some(n) = stack.pop() {
        if let Some(t) = w.get::<Text>(n) {
            out.push(t.0.clone());
        }
        if let Some(c) = w.get::<Children>(n) {
            stack.extend(c.iter());
        }
    }
    out
}

fn has_text(w: &World, e: Entity, s: &str) -> bool {
    texts_under(w, e).iter().any(|t| t == s)
}

fn has_image(w: &World, e: Entity) -> bool {
    let mut stack = vec![e];
    while let Some(n) = stack.pop() {
        if w.get::<ImageNode>(n).is_some() {
            return true;
        }
        if let Some(c) = w.get::<Children>(n) {
            stack.extend(c.iter());
        }
    }
    false
}

fn chip_of(w: &World, field: Entity) -> Entity {
    w.get::<RefField>(field).expect("a field").chip
}

fn ids(w: &World, kind: &RefKind, live: bool) -> Vec<String> {
    refs::candidates(w.resource::<Studio>(), kind, live)
        .into_iter()
        .map(|c| c.id)
        .collect()
}

fn select(w: &mut World, id: &str) {
    scmd(
        w,
        SceneCmd::Select {
            id: id.into(),
            extend: false,
            range: false,
        },
    );
}

/// Opens the picker as the button does and chooses `id`, as the menu would.
fn pick(w: &mut World, field: Entity, id: &'static str) -> bool {
    let button = w
        .query::<(Entity, &RefPick)>()
        .iter(w)
        .find(|(_, p)| p.0 == field)
        .map(|(e, _)| e)
        .expect("the picker button");
    w.trigger(Activate { entity: button });
    w.flush();
    let opened = menu::is_open(w);
    w.trigger(MenuChosen {
        entity: button,
        id: id.into(),
        index: 1,
    });
    menu::close_all(w, false);
    opened
}

/// The fixture project's scenario: the field, the picker, drag and drop, undo, a missing target,
/// the stray quote.
pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let dir = root.to_path_buf();
    p.act(2, "I6: write and open the scene", move |w, _| {
        let _ = fs::write(dir.join(I6), I6_TEXT);
        w.write_message(StudioCommand::OpenDocument {
            rel: I6.into(),
            line: None,
        });
    });
    p.until("I6: the scene is open", 40, |w| {
        studio(w).scene.current.as_deref() == Some(I6) && studio(w).scene.scene.is_some()
    });
    p.act(2, "I6: select the hero", |w, _| select(w, "hero"));
    p.until("I6: Details shows two reference fields", 40, |w| {
        fields(w).len() >= 2
    });
    p.act(8, "I6: the fields render: picture, name, type", |w, r| {
        let (img, _) = field_of(w, "Sprite", Some("image")).expect("Sprite.image");
        r.ok(
            has_text(w, img, "moss.png") && has_text(w, img, "Texture"),
            format!("Sprite.image: name and type ({:?})", texts_under(w, img)),
        );
        let (mat, rf) = field_of(w, "DynamicMaterial3d", None).expect("the newtype's field");
        r.ok(
            matches!(&rf.kind, RefKind::Asset(_))
                && has_text(w, mat, "rock.mat.ron")
                && has_text(w, mat, "Material"),
            format!(
                "DynamicMaterial3d: name and type ({:?})",
                texts_under(w, mat)
            ),
        );
        r.ok(
            !crate::play_ui::support::text_on_screen(w, ".ron\""),
            "the stray trailing quote is gone from the material field",
        );
        r.ok(
            !crate::play_ui::support::text_on_screen(w, "\"materials/rock.mat.ron"),
            "and the material is not drawn as RON text",
        );
        let n = fields(w).len();
        r.ok(n == 2, format!("one field for each reference ({n})"));
    });
    p.until("I6: the texture's thumbnail is in the field", 30, |w| {
        field_of(w, "Sprite", Some("image")).is_some_and(|(e, _)| has_image(w, e))
    });
    p.shot(shots, "i6_fields");
    p.act(4, "I6: the picker lists only what fits", |w, r| {
        let (img, rf) = field_of(w, "Sprite", Some("image")).unwrap();
        let mut textures = ids(w, &rf.kind, false);
        textures.sort();
        r.ok(
            textures == ["textures/moss.png", "textures/ui/icon.png"],
            format!("an Image field lists the textures only ({textures:?})"),
        );
        let (mat, rf) = field_of(w, "DynamicMaterial3d", None).unwrap();
        let mut mats = ids(w, &rf.kind, false);
        mats.sort();
        r.ok(
            mats == ["materials/mossy.mat.ron", "materials/rock.mat.ron"],
            format!("a material field lists the materials only ({mats:?})"),
        );
        let n = refs::menu(w, mat).len();
        r.ok(
            n == mats.len() + 1,
            format!("the menu is None and every one of them ({n})"),
        );
        let first = refs::menu(w, img).len();
        r.ok(first == textures.len() + 1, "the same for the texture");
        // the same list for a Gobo type name
        let prefabs = ids(w, &RefKind::Asset("Prefab".into()), false);
        r.ok(
            prefabs.iter().all(|p| p.ends_with(".scene.ron")),
            format!("a Prefab field lists scenes ({prefabs:?})"),
        );
    });
    p.act(4, "I6: the picker opens and a choice is written", |w, r| {
        let (mat, _) = field_of(w, "DynamicMaterial3d", None).unwrap();
        let opened = pick(w, mat, "materials/mossy.mat.ron");
        r.ok(opened, "the picker button opens the searchable menu");
    });
    p.act(6, "I6: the choice is one undo step", |w, r| {
        r.ok(
            scene_text(w).contains("\"DynamicMaterial3d\": \"materials/mossy.mat.ron\""),
            "the picked path is in the file, as a bare string",
        );
        let (mat, _) = field_of(w, "DynamicMaterial3d", None).unwrap();
        r.ok(
            has_text(w, mat, "mossy.mat.ron"),
            "and the field shows it at once",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "I6: undo puts the field back", |w, r| {
        r.ok(
            scene_text(w).contains("\"DynamicMaterial3d\": \"materials/rock.mat.ron\""),
            "undo brings the old path back",
        );
        let (mat, _) = field_of(w, "DynamicMaterial3d", None).unwrap();
        r.ok(
            has_text(w, mat, "rock.mat.ron"),
            "and the field shows it again",
        );
    });
    // ---- drag and drop -----------------------------------------------------------------------
    p.act(
        4,
        "I6: a material over the texture field: refused",
        |w, r| {
            w.resource_mut::<Studio>().browser.drag = Some(vec!["materials/mossy.mat.ron".into()]);
            let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
            enter(w, img);
            w.flush();
            r.ok(
                w.get::<RefHot>(img) == Some(&RefHot(false)),
                "the field takes the red state",
            );
            r.ok(
                texts_under(w, img)
                    .iter()
                    .any(|t| t.starts_with("not allowed")),
                format!("and says not allowed ({:?})", texts_under(w, img)),
            );
            drop_on(w, img);
            w.flush();
            w.resource_mut::<Studio>().browser.drag = None;
        },
    );
    p.act(6, "I6: the refused drop wrote nothing", |w, r| {
        r.ok(
            scene_text(w).contains("textures/moss.png") && !scene_text(w).contains("mossy"),
            "the file is as it was",
        );
        let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
        r.ok(
            w.get::<RefHot>(img).is_none() && has_text(w, img, "moss.png"),
            "the field is back to normal",
        );
        r.ok(
            crate::play_ui::support::text_on_screen(w, "Cannot drop here"),
            "a toast says why",
        );
    });
    p.act(
        4,
        "I6: an entity over the texture field: refused",
        |w, r| {
            w.resource_mut::<Studio>().scene.drag = Some("pal".into());
            let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
            enter(w, img);
            w.flush();
            r.ok(
                w.get::<RefHot>(img) == Some(&RefHot(false)),
                "an entity is not an asset",
            );
            leave(w, img);
            w.flush();
            r.ok(
                w.get::<RefHot>(img).is_none(),
                "leaving the field takes the state off",
            );
            w.resource_mut::<Studio>().scene.drag = None;
        },
    );
    p.act(
        4,
        "I6: a texture over the texture field: accepted",
        |w, r| {
            w.resource_mut::<Studio>().browser.drag = Some(vec!["textures/ui/icon.png".into()]);
            let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
            enter(w, img);
            w.flush();
            r.ok(
                w.get::<RefHot>(img) == Some(&RefHot(true)),
                "the field lights up",
            );
            drop_on(w, img);
            w.flush();
            w.resource_mut::<Studio>().browser.drag = None;
        },
    );
    p.act(6, "I6: the drop is written, as one undo step", |w, r| {
        r.ok(
            scene_text(w).contains("textures/ui/icon.png"),
            "the dropped path is in the file",
        );
        let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
        r.ok(has_text(w, img, "icon.png"), "and in the field");
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "I6: undo", |w, r| {
        r.ok(
            scene_text(w).contains("textures/moss.png") && !scene_text(w).contains("icon.png"),
            "undo takes the drop back",
        );
    });
    // ---- clear, click ------------------------------------------------------------------------
    p.act(4, "I6: the clear button empties the field", |w, r| {
        let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
        let clear = w
            .query::<(Entity, &RefClear)>()
            .iter(w)
            .find(|(_, c)| c.0 == img)
            .map(|(e, _)| e)
            .unwrap();
        w.trigger(Activate { entity: clear });
        w.flush();
        r.ok(
            has_text(w, img, "None"),
            format!("the field says None ({:?})", texts_under(w, img)),
        );
    });
    p.act(6, "I6: cleared in the file; undo", |w, r| {
        r.ok(
            !scene_text(w).contains("textures/moss.png"),
            "the path is out of the file",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "I6: a click reveals the asset in Assets", |w, r| {
        r.ok(
            scene_text(w).contains("textures/moss.png"),
            "undo brought the path back",
        );
        let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
        let chip = chip_of(w, img);
        click(w, chip, 1);
    });
    p.until("I6: Assets selected the texture", 20, |w| {
        studio(w).browser.single() == Some("textures/moss.png")
    });
    // ---- missing -----------------------------------------------------------------------------
    p.act(2, "I6: select the entity whose texture is gone", |w, _| {
        select(w, "lost")
    });
    p.until("I6: Details shows its field", 30, |w| {
        field_of(w, "Sprite", Some("image")).is_some_and(|(_, r)| r.target == "textures/gone.png")
    });
    p.act(6, "I6: a missing target is red and says so", |w, r| {
        let (img, rf) = field_of(w, "Sprite", Some("image")).unwrap();
        let shown = refs::describe(studio(w), &rf.kind, &rf.target);
        r.ok(shown.missing, "the target is reported missing");
        r.ok(
            has_text(w, img, "missing") && has_text(w, img, "gone.png"),
            format!("the field says missing ({:?})", texts_under(w, img)),
        );
        let red = w
            .resource::<bevy_prism::inspector::theme::PrismTheme>()
            .color(bevy_prism::inspector::theme::token::STATUS_ERROR);
        r.ok(
            w.get::<BorderColor>(img).is_some_and(|b| b.top == red),
            "with a red frame",
        );
        let chip = chip_of(w, img);
        click(w, chip, 1);
    });
    p.act(4, "I6: a click on a missing target does nothing", |w, r| {
        r.ok(
            studio(w).browser.single() == Some("textures/moss.png"),
            "Assets keeps its selection",
        );
        select(w, "hero");
    });
    p.act(4, "I6: the live rules", |_, r| {
        use prism_scene::Value;
        let live = crate::live_value::live_id(7);
        let v = refs::value_for(&RefKind::Entity, true, &live);
        r.ok(
            v == Value::Int(7) && crate::live_value::leaf_json(&FieldKind::Entity, &v).is_some(),
            "a running entity is written as its bits",
        );
        r.ok(
            crate::live_value::leaf_json(&FieldKind::Asset, &Value::Str("a.png".into())).is_some(),
            "an asset path is written live as a string",
        );
    });
}

/// The Gobo exports, on the copy of Volley the scenario opened.
pub fn on_volley(p: &mut Prog, shots: &Option<PathBuf>) {
    p.act(2, "I6: open the arena", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/levels/arena.scene.ron".into(),
            line: None,
        });
    });
    p.until("I6: the arena is the scene", 60, |w| {
        // (the arena's tree is five rows while the formation's forty enemies are folded)
        studio(w).scene.current.as_deref() == Some("assets/levels/arena.scene.ron")
            && studio(w).scene.rows.len() >= 5
    });
    p.act(2, "I6: select the formation", |w, _| select(w, "formation"));
    p.until(
        "I6: the formation's flagship is a reference field",
        90,
        |w| {
            field_of(w, "Formation", Some("flagship"))
                .is_some_and(|(_, r)| r.kind == RefKind::Entity && r.target == "enemy_0_0")
        },
    );
    p.act(8, "I6: the Entity export shows the entity", |w, r| {
        let (f, rf) = field_of(w, "Formation", Some("flagship")).unwrap();
        r.ok(
            has_text(w, f, "Enemy 1.1") && has_text(w, f, "Entity"),
            format!(
                "the export shows the entity's name ({:?})",
                texts_under(w, f)
            ),
        );
        r.ok(rf.wrapped, "it is written as Ref(\"id\"), Gobo's grammar");
        let n = studio(w)
            .scene
            .scene
            .as_ref()
            .map_or(0, |s| s.entities.len());
        let got = ids(w, &RefKind::Entity, false).len();
        r.ok(
            n > 40 && got == n,
            format!("the picker lists every entity of the scene ({got} of {n})"),
        );
        r.ok(
            !texts_under(w, f).iter().any(|t| t.contains('"')),
            "no quotes in the field",
        );
    });
    p.shot(shots, "i6_gobo_entity");
    p.act(4, "I6: an asset over the Entity export: refused", |w, r| {
        w.resource_mut::<Studio>().browser.drag = Some(vec!["prefabs/ship.scene.ron".into()]);
        let (f, _) = field_of(w, "Formation", Some("flagship")).unwrap();
        enter(w, f);
        w.flush();
        r.ok(
            w.get::<RefHot>(f) == Some(&RefHot(false)),
            "an Entity field refuses an asset",
        );
        drop_on(w, f);
        w.flush();
        w.resource_mut::<Studio>().browser.drag = None;
    });
    p.act(6, "I6: and wrote nothing", |w, r| {
        r.ok(
            scene_text(w).contains("flagship: Ref(\"enemy_0_0\")"),
            "the scene still names the first enemy",
        );
        w.resource_mut::<Studio>().scene.drag = Some("enemy_0_1".into());
        let (f, _) = field_of(w, "Formation", Some("flagship")).unwrap();
        enter(w, f);
        w.flush();
        r.ok(
            w.get::<RefHot>(f) == Some(&RefHot(true)),
            "an entity from the Hierarchy lights the field",
        );
        drop_on(w, f);
        w.flush();
        w.resource_mut::<Studio>().scene.drag = None;
    });
    p.act(6, "I6: the dropped entity is the export", |w, r| {
        r.ok(
            scene_text(w).contains("flagship: Ref(\"enemy_0_1\")"),
            "the scene has Ref(\"enemy_0_1\")",
        );
        let (f, _) = field_of(w, "Formation", Some("flagship")).unwrap();
        r.ok(has_text(w, f, "Enemy 1.2"), "and the field its name");
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "I6: undo, then a target that is not there", |w, r| {
        r.ok(
            scene_text(w).contains("flagship: Ref(\"enemy_0_0\")"),
            "undo brings the first enemy back",
        );
        let (f, _) = field_of(w, "Formation", Some("flagship")).unwrap();
        refs::set(w, f, "ghost");
        r.ok(
            has_text(w, f, "missing") && has_text(w, f, "ghost"),
            format!(
                "a missing entity is shown as such ({:?})",
                texts_under(w, f)
            ),
        );
    });
    p.act(6, "I6: the missing entity is a Ref in the file", |w, r| {
        r.ok(
            scene_text(w).contains("flagship: Ref(\"ghost\")"),
            "it was written as Ref(\"ghost\")",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(
        8,
        "I6: undone; a click selects the entity in the Hierarchy",
        |w, r| {
            r.ok(
                scene_text(w).contains("flagship: Ref(\"enemy_0_0\")"),
                "back to the first enemy",
            );
            let (f, _) = field_of(w, "Formation", Some("flagship")).unwrap();
            let chip = chip_of(w, f);
            click(w, chip, 1);
        },
    );
    p.until("I6: the Hierarchy selected the enemy", 20, |w| {
        studio(w).scene.primary() == Some("enemy_0_0")
    });
    // ---- the ship prefab: an Asset<Prefab> export, and the stray quote -----------------------
    p.act(2, "I6: open the ship prefab", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/prefabs/ship.scene.ron".into(),
            line: None,
        });
    });
    p.until("I6: the prefab is the scene", 40, |w| {
        studio(w).scene.current.as_deref() == Some("assets/prefabs/ship.scene.ron")
            && studio(w).scene.scene.is_some()
    });
    p.act(2, "I6: select the ship", |w, _| select(w, "ship"));
    p.until("I6: the ship's shot is a reference field", 90, |w| {
        field_of(w, "Ship", Some("shot"))
            .is_some_and(|(_, r)| r.kind == RefKind::Asset("Prefab".into()))
    });
    p.act(
        8,
        "I6: the Asset<Prefab> export and the material",
        |w, r| {
            let (f, rf) = field_of(w, "Ship", Some("shot")).unwrap();
            r.ok(
                rf.target == "prefabs/bullet_player.scene.ron"
                    && has_text(w, f, "bullet_player.scene.ron")
                    && has_text(w, f, "Scene"),
                format!("the export shows the prefab ({:?})", texts_under(w, f)),
            );
            let prefabs = ids(w, &rf.kind, false);
            let kinds: Vec<String> = studio(w)
                .session()
                .and_then(|s| {
                    s.with_library(|lib| {
                        prefabs
                            .iter()
                            .filter_map(|p| lib.files().get(p).map(|i| i.kind.as_str().to_string()))
                            .collect()
                    })
                })
                .unwrap_or_default();
            r.ok(
                prefabs.len() >= 8 && kinds.iter().all(|k| k == "Scene"),
                format!("the picker lists the project's scenes ({})", prefabs.len()),
            );
            r.ok(
                !prefabs.iter().any(|p| p.contains("materials/")),
                "and no material",
            );
            let (m, _) = field_of(w, "DynamicMaterial3d", None).expect("the material field");
            r.ok(
                has_text(w, m, "shard_ship.mat.ron"),
                format!(
                    "the material field names the file ({:?})",
                    texts_under(w, m)
                ),
            );
            r.ok(
                !crate::play_ui::support::text_on_screen(w, ".ron\""),
                "no stray quote on Volley's ship",
            );
            w.resource_mut::<Studio>().browser.drag =
                Some(vec!["materials/shard_ship.mat.ron".into()]);
            enter(w, f);
            w.flush();
            r.ok(
                w.get::<RefHot>(f) == Some(&RefHot(false)),
                "a material over the Prefab export is refused",
            );
            leave(w, f);
            w.flush();
            w.resource_mut::<Studio>().browser.drag =
                Some(vec!["prefabs/bullet_enemy.scene.ron".into()]);
            enter(w, f);
            w.flush();
            r.ok(
                w.get::<RefHot>(f) == Some(&RefHot(true)),
                "a prefab lights it",
            );
            drop_on(w, f);
            w.flush();
            w.resource_mut::<Studio>().browser.drag = None;
        },
    );
    p.shot(shots, "i6_gobo_asset");
    p.act(6, "I6: the dropped prefab is written; undo", |w, r| {
        r.ok(
            scene_text(w).contains("shot: \"prefabs/bullet_enemy.scene.ron\""),
            "the scene has the dropped prefab",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "I6: undone", |w, r| {
        r.ok(
            scene_text(w).contains("shot: \"prefabs/bullet_player.scene.ron\""),
            "undo brings the player's bullet back",
        );
    });
}
