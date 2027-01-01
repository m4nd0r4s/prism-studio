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
            mats.iter().all(|m| m.ends_with(".mat.ron"))
                && ["materials/mossy.mat.ron", "materials/rock.mat.ron"]
                    .iter()
                    .all(|m| mats.iter().any(|x| x == m)),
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
            prefabs.iter().all(|p| p.ends_with(".prefab.ron")),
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
    // (error toasts of earlier scenarios stay until dismissed and a full stack holds the next one
    // back: the refusal's toast needs room)
    p.act(4, "I6: no toasts left over", |w, _| {
        w.resource_scope(
            |w: &mut World, mut t: Mut<bevy_prism::inspector::widgets::kit::toast::Toasts>| {
                let mut c = w.commands();
                t.clear(&mut c);
            },
        );
    });
    p.act(6, "I6: the toasts are gone", |_, _| {});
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
    // (the toast is queued by the drop and drawn a few frames later, more of them in a long run)
    p.until("I6: the toast is on screen", 20, |w| {
        crate::play_ui::support::text_on_screen(w, "Cannot drop here")
    });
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
    p.act(
        8,
        "I6: a double click reveals the asset in Assets",
        |w, r| {
            r.ok(
                scene_text(w).contains("textures/moss.png"),
                "undo brought the path back",
            );
            let (img, _) = field_of(w, "Sprite", Some("image")).unwrap();
            let chip = chip_of(w, img);
            click(w, chip, 2); // a single click only pings (I9)
        },
    );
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
        w.resource_mut::<Studio>().browser.drag = Some(vec!["prefabs/ship.prefab.ron".into()]);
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
            click(w, chip, 2); // a single click only pings (I9)
        },
    );
    p.until("I6: the Hierarchy selected the enemy", 20, |w| {
        studio(w).scene.primary() == Some("enemy_0_0")
    });
    // ---- the ship prefab: an Asset<Prefab> export, and the stray quote -----------------------
    p.act(2, "I6: open the ship prefab", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/prefabs/ship.prefab.ron".into(),
            line: None,
        });
    });
    p.until("I6: the prefab is the scene", 40, |w| {
        studio(w).scene.current.as_deref() == Some("assets/prefabs/ship.prefab.ron")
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
                rf.target == "prefabs/bullet_player.prefab.ron"
                    && has_text(w, f, "bullet_player.prefab.ron")
                    && has_text(w, f, "Prefab"),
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
                prefabs.len() >= 8 && kinds.iter().all(|k| k == "Prefab"),
                format!("the picker lists the project's prefabs ({})", prefabs.len()),
            );
            r.ok(
                !prefabs.iter().any(|p| p.starts_with("materials/")),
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
                Some(vec!["prefabs/bullet_enemy.prefab.ron".into()]);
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
            scene_text(w).contains("shot: \"prefabs/bullet_enemy.prefab.ron\""),
            "the scene has the dropped prefab",
        );
        w.write_message(StudioCommand::Undo);
    });
    p.act(8, "I6: undone", |w, r| {
        r.ok(
            scene_text(w).contains("shot: \"prefabs/bullet_player.prefab.ron\""),
            "undo brings the player's bullet back",
        );
    });
}

// ---- real pointer clicks on the reference field's buttons ---------------------------------------
//
// The other steps of this file trigger `Activate` and `PointerClick` on the buttons themselves, as a
// script does. A real click is the window's cursor and button messages, picked by Bevy, and it
// bubbles: a `Clickable` row that sent `Deselect` under the Details panel emptied Properties on every
// click on the `×` and the `⌕`, and no step of this file could see it.

use bevy::input::ButtonState;

use crate::details_ui::MenuButton;
use crate::ui::Clickable;

/// Volley's Director: the `waves` field of its behaviour.
fn waves(w: &mut World) -> Option<(Entity, RefField)> {
    field_of(w, "Director", Some("waves"))
}

fn waves_clear(w: &mut World) -> Option<Entity> {
    let (f, _) = waves(w)?;
    w.query::<(Entity, &RefClear)>()
        .iter(w)
        .find(|(_, c)| c.0 == f)
        .map(|(e, _)| e)
}

fn waves_pick(w: &mut World) -> Option<Entity> {
    let (f, _) = waves(w)?;
    w.query::<(Entity, &RefPick)>()
        .iter(w)
        .find(|(_, c)| c.0 == f)
        .map(|(e, _)| e)
}

fn waves_chip(w: &mut World) -> Option<Entity> {
    waves(w).map(|(f, _)| chip_of(w, f))
}

/// The `⋮` of the Director behaviour's header.
fn director_menu(w: &mut World) -> Option<Entity> {
    w.query::<(Entity, &MenuButton, &crate::details_ui::ApplyScope)>()
        .iter(w)
        .find(|(_, k, s)| {
            **k == MenuButton::Component && s.0.as_deref().is_some_and(|c| c.ends_with("Director"))
        })
        .map(|(e, _, _)| e)
}

/// Whether the pointer is over `target` or something inside it.
pub(super) fn pointer_on(w: &World, target: Entity) -> bool {
    use bevy::picking::hover::HoverMap;
    let Some(map) = w.get_resource::<HoverMap>() else {
        return false;
    };
    map.values().flat_map(|h| h.keys().copied()).any(|mut e| {
        loop {
            if e == target {
                return true;
            }
            match w.get::<ChildOf>(e) {
                Some(p) => e = p.parent(),
                None => return false,
            }
        }
    })
}

/// A real click on what `find` returns: the cursor moves onto it (and the check says whether the
/// pointer is over it), the button goes down, and up.
pub(super) fn real_click(p: &mut Prog, what: &'static str, find: fn(&mut World) -> Option<Entity>) {
    p.act(
        4,
        &format!("I6: {what}: the pointer moves onto it"),
        move |w, r| {
            let Some(e) = find(w) else {
                r.ok(false, "the control is on screen");
                return;
            };
            match super::i3::center_of(w, e) {
                Some(at) => super::i3::mouse_to(w, at),
                None => r.ok(false, "the control has a place on screen"),
            }
        },
    );
    p.act(
        2,
        &format!("I6: {what}: the pointer is over it, press"),
        move |w, r| {
            if let Some(e) = find(w) {
                r.ok(
                    pointer_on(w, e),
                    format!("the pointer is on it ({})", super::i3::hover(w)),
                );
                if !pointer_on(w, e) {
                    use bevy::picking::{hover::HoverMap, pointer::PointerLocation};
                    let at: Vec<_> = w
                        .query::<&PointerLocation>()
                        .iter(w)
                        .filter_map(|l| l.location().map(|l| l.position))
                        .collect();
                    let over: Vec<Entity> = w
                        .resource::<HoverMap>()
                        .values()
                        .flat_map(|h| h.keys().copied())
                        .collect();
                    for o in over {
                        let said = w
                            .get::<Children>(o)
                            .and_then(|c| c.iter().find_map(|c| w.get::<Text>(c)))
                            .map(|t| t.0.clone());
                        eprintln!(
                            "  over {o} {said:?} at {:?}, size {:?}",
                            super::i3::center_of(w, o),
                            w.get::<ComputedNode>(o).map(|n| n.size())
                        );
                    }
                    eprintln!(
                        "{what}: {e} is at {:?}, the pointers at {at:?}",
                        super::i3::center_of(w, e)
                    );
                }
            }
            super::i3::mouse(w, ButtonState::Pressed);
        },
    );
    p.act(10, &format!("I6: {what}: release"), |w, _| {
        super::i3::mouse(w, ButtonState::Released);
    });
}

static BASE_DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static BASE_SEL: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);

fn ping_done(w: &World) -> u32 {
    w.resource::<crate::ping::PingState>().done
}

fn flagship_chip(w: &mut World) -> Option<Entity> {
    field_of(w, "Formation", Some("flagship")).map(|(f, _)| chip_of(w, f))
}

/// `n` real clicks in a row (a double click is two in quick succession) on what `find` returns.
fn real_clicks_n(
    p: &mut Prog,
    what: &'static str,
    find: fn(&mut World) -> Option<Entity>,
    n: usize,
) {
    p.act(
        4,
        &format!("I9: {what}: the pointer moves onto it"),
        move |w, r| match find(w).and_then(|e| super::i3::center_of(w, e)) {
            Some(at) => super::i3::mouse_to(w, at),
            None => r.ok(false, "the control is on screen"),
        },
    );
    for i in 0..n {
        p.act(2, &format!("I9: {what}: press {i}"), |w, _| {
            super::i3::mouse(w, ButtonState::Pressed);
        });
        p.act(1, &format!("I9: {what}: release {i}"), |w, _| {
            super::i3::mouse(w, ButtonState::Released);
        });
    }
    p.act(6, &format!("I9: {what}: done"), |_, _| {});
}

fn director_selected(w: &World) -> bool {
    studio(w).scene.primary() == Some("director")
}

/// What the buttons of Director's `waves` field do under a real pointer, and that nothing in the
/// Details panel turns a click into a `Deselect`. On the copy of Volley the scenario opened.
pub fn real_clicks(p: &mut Prog, shots: &Option<PathBuf>) {
    p.act(2, "I6 clicks: open the arena", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/levels/arena.scene.ron".into(),
            line: None,
        });
    });
    p.until("I6 clicks: the arena is the scene", 60, |w| {
        studio(w).scene.current.as_deref() == Some("assets/levels/arena.scene.ron")
            && studio(w).scene.rows.len() >= 5
    });
    p.act(2, "I6 clicks: select the Director", |w, _| {
        select(w, "director")
    });
    p.until("I6 clicks: its waves is a reference field", 90, |w| {
        waves(w).is_some_and(|(_, r)| {
            r.kind == RefKind::Asset("Data".into()) && r.target == "data/waves/wave_1.data.ron"
        }) && waves_clear(w).is_some()
            && waves_pick(w).is_some()
    });
    p.act(4, "I6 clicks: no row of Properties deselects", |w, r| {
        let deselecting = w
            .query::<&Clickable>()
            .iter(w)
            .filter(|c| matches!(c.command, StudioCommand::Scene(SceneCmd::Deselect)))
            .count();
        r.ok(
            deselecting == 0,
            format!("no clickable row sends Deselect ({deselecting})"),
        );
        let doubled = w
            .query_filtered::<Entity, (With<crate::ui::ActionRow>, With<Clickable>)>()
            .iter(w)
            .count();
        r.ok(doubled == 0, "no control is both an action and a row");
        r.ok(director_selected(w), "the Director is selected");
    });
    p.shot(shots, "i6_click_director");

    // ---- the chip: a click PINGS the asset in Assets (I9): the folder opens, the row is scrolled
    // into view and pulses; nothing is selected, so Properties stays on the Director -------------
    p.act(1, "I9 ping: note what Assets has selected", |w, _| {
        BASE_DONE.store(ping_done(w), std::sync::atomic::Ordering::SeqCst);
        *BASE_SEL.lock().unwrap() = Some(studio(w).browser.selection.clone());
    });
    real_click(p, "the field", waves_chip);
    p.until("I9 ping: the ping played to its end", 600, |w| {
        ping_done(w) > BASE_DONE.load(std::sync::atomic::Ordering::SeqCst)
    });
    p.act(
        4,
        "I9 ping: it showed the asset and changed no selection",
        |w, r| {
            let before = BASE_SEL.lock().unwrap().clone().unwrap_or_default();
            r.ok(
                studio(w).browser.selection == before,
                format!(
                    "Assets' selection is untouched ({:?})",
                    studio(w).browser.selection
                ),
            );
            r.ok(
                studio(w).browser.dir == "data/waves",
                format!(
                    "Assets went to the asset's folder ({:?})",
                    studio(w).browser.dir
                ),
            );
            r.ok(director_selected(w), "the scene's selection is untouched");
            r.ok(
                waves(w).is_some_and(|(_, r)| r.target == "data/waves/wave_1.data.ron")
                    && waves_clear(w).is_some(),
                "Properties still shows the Director's field",
            );
            let last = w.resource::<crate::ping::PingState>().last.clone();
            r.ok(
                last.as_ref().is_some_and(|l| {
                    l.target
                        == Some(crate::ping::PingTarget::Asset(
                            "data/waves/wave_1.data.ron".into(),
                        ))
                }),
                format!(
                    "the ping was on the wave ({:?})",
                    last.as_ref().map(|l| &l.target)
                ),
            );
            r.ok(
                last.as_ref()
                    .is_some_and(|l| l.frames_on_row >= 10 && l.peak_alpha > 0.3),
                format!(
                    "the pulse was drawn on the asset's cell ({} frames, peak alpha {:.2})",
                    last.as_ref().map_or(0, |l| l.frames_on_row),
                    last.as_ref().map_or(0.0, |l| l.peak_alpha)
                ),
            );
            r.ok(
                w.query::<&crate::ping::PingFlash>().iter(w).count() == 0,
                "and the overlay is gone when it ends",
            );
        },
    );
    p.shot(shots, "i9_ping_asset");

    // ---- a double click opens the asset --------------------------------------------------------
    real_clicks_n(p, "the field, twice", waves_chip, 2);
    p.until("I9 ping: the double click opened the wave", 120, |w| {
        studio(w)
            .session()
            .and_then(|s| {
                s.docs()
                    .active_doc()
                    .map(|d| d.rel().ends_with("wave_1.data.ron"))
            })
            .unwrap_or(false)
    });
    p.act(2, "I9 ping: back to the arena and its Director", |w, _| {
        w.write_message(StudioCommand::OpenDocument {
            rel: "assets/levels/arena.scene.ron".into(),
            line: None,
        });
    });
    p.until("I9 ping: the arena is back", 90, |w| {
        studio(w)
            .session()
            .and_then(|s| {
                s.docs()
                    .active_doc()
                    .map(|d| d.rel().ends_with("arena.scene.ron"))
            })
            .unwrap_or(false)
    });
    p.act(2, "I9 ping: select the Director", |w, _| {
        select(w, "director")
    });
    p.until("I6 clicks: Properties is the Director's again", 40, |w| {
        director_selected(w)
            && waves(w).is_some_and(|(_, r)| r.target == "data/waves/wave_1.data.ron")
            && waves_clear(w).is_some()
            && waves_pick(w).is_some()
    });

    // ---- an entity reference: the Formation's flagship pings the Hierarchy ----------------------
    p.act(2, "I9 ping: select the Formation", |w, _| {
        select(w, "formation");
    });
    p.until("I9 ping: its flagship is a reference field", 90, |w| {
        field_of(w, "Formation", Some("flagship"))
            .is_some_and(|(_, r)| r.kind == RefKind::Entity && r.target == "enemy_0_0")
    });
    p.act(
        1,
        "I9 ping: fold the formation, note the counters",
        |w, _| {
            BASE_DONE.store(ping_done(w), std::sync::atomic::Ordering::SeqCst);
            // the ping must open a folded parent to show the flagship
            if !studio(w).scene.collapsed.contains("formation") {
                scmd(w, SceneCmd::Toggle("formation".into()));
            }
        },
    );
    real_click(p, "the flagship", flagship_chip);
    p.until("I9 ping: the Hierarchy ping played to its end", 600, |w| {
        ping_done(w) > BASE_DONE.load(std::sync::atomic::Ordering::SeqCst)
    });
    p.act(
        4,
        "I9 ping: it opened the parent and selected nothing",
        |w, r| {
            r.ok(
                studio(w).scene.primary() == Some("formation"),
                format!(
                    "the selection is still the Formation ({:?})",
                    studio(w).scene.selection
                ),
            );
            r.ok(
                !studio(w).scene.collapsed.contains("formation"),
                "the folded parent was opened to show the flagship",
            );
            let last = w.resource::<crate::ping::PingState>().last.clone();
            r.ok(
                last.as_ref().is_some_and(|l| {
                    l.target == Some(crate::ping::PingTarget::Entity("enemy_0_0".into()))
                }),
                format!(
                    "the ping was on the flagship ({:?})",
                    last.as_ref().map(|l| &l.target)
                ),
            );
            r.ok(
                last.as_ref()
                    .is_some_and(|l| l.frames_on_row >= 10 && l.peak_alpha > 0.3),
                format!(
                    "the pulse was drawn on the flagship's row ({} frames)",
                    last.as_ref().map_or(0, |l| l.frames_on_row)
                ),
            );
            r.ok(
                field_of(w, "Formation", Some("flagship")).is_some(),
                "Properties still shows the Formation",
            );
        },
    );
    p.shot(shots, "i9_ping_entity");
    real_clicks_n(p, "the flagship, twice", flagship_chip, 2);
    p.act(6, "I9 ping: a double click selects the entity", |w, r| {
        r.ok(
            studio(w).scene.primary() == Some("enemy_0_0"),
            format!("the flagship is selected ({:?})", studio(w).scene.selection),
        );
    });
    p.act(2, "I9 ping: select the Director again", |w, _| {
        select(w, "director")
    });
    p.until(
        "I6 clicks: Properties is the Director's once more",
        40,
        |w| {
            director_selected(w)
                && waves(w).is_some_and(|(_, r)| r.target == "data/waves/wave_1.data.ron")
                && waves_clear(w).is_some()
                && waves_pick(w).is_some()
        },
    );

    // ---- ⌕ opens the picker -------------------------------------------------------------------
    real_click(p, "⌕", waves_pick);
    p.act(4, "I6 clicks: ⌕ opened the picker", |w, r| {
        r.ok(menu::is_open(w), "the picker is open");
        r.ok(director_selected(w), "and the Director is still selected");
        r.ok(waves(w).is_some(), "and the field is still on screen");
        menu::close_all(w, false);
    });

    // ---- × clears ------------------------------------------------------------------------------
    real_click(p, "×", waves_clear);
    p.act(4, "I6 clicks: × cleared the value", |w, r| {
        r.ok(director_selected(w), "the Director is still selected");
        r.ok(
            waves(w).is_some_and(|(_, r)| r.target.is_empty()),
            "the field is empty",
        );
        r.ok(
            !scene_text(w).contains("data/waves/wave_1.data.ron\""),
            "and the scene no longer names the wave",
        );
    });
    p.shot(shots, "i6_click_cleared");
    p.act(2, "I6 clicks: undo", |w, _| {
        w.write_message(StudioCommand::Undo);
    });
    p.until("I6 clicks: the wave is back", 20, |w| {
        waves(w).is_some_and(|(_, r)| r.target == "data/waves/wave_1.data.ron")
    });

    // ---- the picker, then a choice, with the pointer; the choice is written -----------------------
    real_click(p, "⌕ again", waves_pick);
    let chosen = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let chose = chosen.clone();
    p.act(6, "I6 clicks: choose from the picker", move |w, r| {
        r.ok(menu::is_open(w), "the picker opens a second time");
        let button = waves_pick(w).expect("the button");
        // the menu's own pick, as a click on one of its rows sends it
        let other = ids(w, &RefKind::Asset("Data".into()), false)
            .into_iter()
            .find(|i| i != "data/waves/wave_1.data.ron");
        match other {
            Some(id) => {
                w.trigger(MenuChosen {
                    entity: button,
                    id: id.clone().into(),
                    index: 1,
                });
                *chose.lock().unwrap() = Some(id);
            }
            None => r.ok(false, "another data asset to choose"),
        }
        menu::close_all(w, false);
    });
    p.act(8, "I6 clicks: the choice is written", move |w, r| {
        let id = chosen.lock().unwrap().take();
        if let Some(id) = id {
            r.ok(
                scene_text(w).contains(&format!("\"{id}\"")),
                format!("{id} is in the scene"),
            );
        }
        r.ok(director_selected(w), "and the Director is still selected");
    });
    p.act(2, "I6 clicks: undo the choice", |w, _| {
        w.write_message(StudioCommand::Undo);
    });

    // ---- the other controls of Properties: the same click, the same selection ------------------
    real_click(p, "the behaviour's ⋮", director_menu);
    p.act(4, "I6 clicks: ⋮ opened its menu", |w, r| {
        r.ok(menu::is_open(w), "the component menu is open");
        r.ok(director_selected(w), "and the Director is still selected");
        menu::close_all(w, false);
    });
}
