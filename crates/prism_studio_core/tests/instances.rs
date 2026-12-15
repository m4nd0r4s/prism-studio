//! Instances, variants and Apply to prefab on real files (session S8): the pedestal scenario of the
//! Studio 0.2 gate, with no window.
//!
//! A prefab (`crystal_pedestal`), a red variant, a hall with three instances. Every override is one
//! line of the hall; Apply to prefab moves a line into another file as one undoable group; the
//! diff after saving is the lines the user meant.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use prism_doc::diff_lines;
use prism_scene::patch::Address;
use prism_scene::resolve::{MemLoader, ProblemKind, Resolved, Source, inspect, resolve, source_of};
use prism_scene::{Value, format};
use prism_studio_core::document::Documents;
use prism_studio_core::instance::{
    Revert, SceneCache, Scope, Target, add_inside, apply_to, clean, instantiate, remove_inside,
    revert, set_override, set_param, target_of,
};
use prism_studio_core::kind::KindRegistry;
use prism_studio_core::scene::{self, SceneOpError};

const PREFAB_ASSET: &str = "scenes/prefabs/crystal_pedestal.prefab.ron";
const RED_ASSET: &str = "scenes/prefabs/crystal_pedestal_red.prefab.ron";
const HALL_ASSET: &str = "scenes/levels/hall.scene.ron";

const PREFAB: &str = r#"// assets/scenes/prefabs/crystal_pedestal.prefab.ron
(
    version: 1,
    role: Prefab,
    name: "Crystal Pedestal",
    expose: [
        ( name: "tint", ty: Color, doc: "Crystal and glow colour", binds: ["crystal:CrystalLook.tint", "glow:PointLight.color"] ),
        ( name: "pulse_period", ty: Float, range: (0.2, 8.0), unit: "s", binds: ["crystal:Pulse.period"] ),
    ],
    sealed: [ "base:Mesh3d" ],
    entities: [
        ( id: "base", name: "Base", components: { "Mesh3d": "models/pedestal.glb#Mesh0", "Transform": ( translation: (0.0, 0.0, 0.0) ) } ),
        ( id: "crystal", name: "Crystal", parent: "base",
          components: {
              "CrystalLook": ( tint: (1.0, 1.0, 1.0, 1.0), facets: 6 ),
              "Pulse": ( period: 2.0 ),
          } ),
        ( id: "glow", name: "Glow", parent: "crystal", components: { "PointLight": ( intensity: 4000.0, range: 6.0, color: (1.0, 1.0, 1.0, 1.0) ) } ),
        ( id: "sparkles", name: "Sparkles", parent: "crystal", components: { "VfxPlayer": ( looping: true ) } ),
    ],
)
"#;

const RED: &str = r#"// a variant is only a base and a patch
(
    version: 1,
    role: Variant,
    name: "Crystal Pedestal (red)",
    base: "scenes/prefabs/crystal_pedestal.prefab.ron",
    overrides: {
        "$tint": (1.0, 0.25, 0.3, 1.0),
        "sparkles:VfxPlayer.looping": false,
    },
)
"#;

const HALL: &str = r#"// the hall
(
    version: 1,
    role: Level,
    name: "Hall",
    entities: [
        ( id: "sun", name: "Sun", components: { "DirectionalLight": ( illuminance: 11000.0 ) } ),
        ( id: "pedestal_a", name: "Pedestal A", of: "scenes/prefabs/crystal_pedestal_red.prefab.ron",
          at: ( translation: (4.0, 0.0, -2.0) ) ),
        ( id: "pedestal_b", name: "Pedestal B", of: "scenes/prefabs/crystal_pedestal_red.prefab.ron",
          at: ( translation: (8.0, 0.0, -2.0) ) ),
        ( id: "pedestal_c", name: "Pedestal C", of: "scenes/prefabs/crystal_pedestal.prefab.ron" ),
    ],
)
"#;

struct Fx {
    _dir: tempfile::TempDir,
    root: PathBuf,
    docs: Documents,
    hall: String,
    cache: SceneCache,
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    for (asset, text) in [(PREFAB_ASSET, PREFAB), (RED_ASSET, RED), (HALL_ASSET, HALL)] {
        let p = root.join("assets").join(asset);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let mut docs = Documents::new(&root, Arc::new(KindRegistry::builtin()));
    let hall = docs.open(root.join("assets").join(HALL_ASSET)).unwrap();
    Fx {
        _dir: dir,
        root,
        docs,
        hall,
        cache: SceneCache::default(),
    }
}

impl Fx {
    fn text(&self, rel: &str) -> String {
        self.docs.get(rel).unwrap().text().to_string()
    }

    fn rel(&self, asset: &str) -> String {
        format!("assets/{asset}")
    }

    fn abs_fn(&self) -> impl Fn(&str) -> Option<PathBuf> + 'static {
        let root = self.root.clone();
        move |a| Some(root.join("assets").join(a))
    }

    /// The chain files as they are on disk (what `apply_to` needs to know the chain).
    fn mem(&self) -> MemLoader {
        let mut m = MemLoader::new();
        for asset in [PREFAB_ASSET, RED_ASSET, HALL_ASSET] {
            m.add(
                asset,
                &fs::read_to_string(self.root.join("assets").join(asset)).unwrap(),
            );
        }
        m
    }

    /// The hall resolved through the open documents.
    fn resolved(&self) -> Resolved {
        let abs = self.abs_fn();
        let loader = self.cache.loader(&self.docs, &abs);
        let hall = scene::read(self.docs.get(&self.hall).unwrap()).unwrap();
        resolve(&hall, &loader)
    }
}

fn s(x: &str) -> String {
    x.to_string()
}

fn path(p: &[&str]) -> Vec<String> {
    p.iter().map(|x| x.to_string()).collect()
}

fn field_of(r: &Resolved, id: &str, ty: &str, field: &str) -> Value {
    r.scene
        .get(id)
        .unwrap()
        .component(ty)
        .unwrap()
        .value
        .field(field)
        .cloned()
        .unwrap_or(Value::Unit)
}

fn vec4(a: f64, b: f64, c: f64, d: f64) -> Value {
    Value::Tuple(
        None,
        vec![
            Value::Float(a),
            Value::Float(b),
            Value::Float(c),
            Value::Float(d),
        ],
    )
}

#[test]
fn the_hall_resolves_through_open_documents_and_files() {
    let f = fx();
    let r = f.resolved();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!(r.scene.entities.len(), 1 + 4 * 3);
    assert_eq!(
        field_of(&r, "pedestal_a.crystal", "CrystalLook", "tint").to_ron(),
        "(1.0, 0.25, 0.3, 1.0)"
    );
    assert_eq!(
        field_of(&r, "pedestal_c.crystal", "CrystalLook", "tint").to_ron(),
        "(1.0, 1.0, 1.0, 1.0)"
    );
    assert!(r.deps.contains(&RED_ASSET.to_string()) && r.deps.contains(&PREFAB_ASSET.to_string()));
}

#[test]
fn an_override_is_one_line_and_a_revert_gives_the_file_back_byte_for_byte() {
    let mut f = fx();
    let before = f.text(&f.hall);
    let glow = target_of(
        &scene::read(f.docs.get(&f.hall).unwrap()).unwrap(),
        "pedestal_a.glow",
    );
    assert_eq!(
        glow,
        Target::Inside {
            host: Some(s("pedestal_a")),
            path: path(&["glow"])
        }
    );
    let intensity = path(&["intensity"]);
    let range = path(&["range"]);
    let d = f.docs.get_mut(&f.hall).unwrap();
    // The first override of an instance opens its `overrides: { }` block (two lines of braces)
    // around the override's own line; nothing else in the file changes.
    set_override(
        d,
        &glow,
        "PointLight",
        &intensity,
        &Value::Float(9000.0),
        None,
    )
    .unwrap();
    let one = d.text().to_string();
    assert_eq!(diff_lines(&before, &one), (0, 3), "{one}");
    assert!(
        one.contains("\"glow:PointLight.intensity\": 9000.0"),
        "{one}"
    );
    // A second override is one more line in the same map.
    set_override(d, &glow, "PointLight", &range, &Value::Float(2.5), None).unwrap();
    let two = d.text().to_string();
    assert_eq!(diff_lines(&one, &two), (0, 1), "{two}");
    assert_eq!(two.matches("glow:PointLight").count(), 2);
    // Setting the same one again changes that line only.
    set_override(d, &glow, "PointLight", &range, &Value::Float(3.5), None).unwrap();
    assert_eq!(diff_lines(&two, d.text()), (1, 1));
    // The resolved scene sees them.
    let r = f.resolved();
    assert_eq!(
        field_of(&r, "pedestal_a.glow", "PointLight", "intensity"),
        Value::Float(9000.0)
    );
    // Revert one: that line goes, and only that line.
    let d = f.docs.get_mut(&f.hall).unwrap();
    let n = revert(
        d,
        &glow,
        &Revert::Field {
            comp: s("PointLight"),
            field: range,
        },
    )
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!(diff_lines(&one, d.text()), (0, 0), "back to one override");
    // Revert the last: the whole `overrides` goes, and the file is what it was.
    revert(
        d,
        &glow,
        &Revert::Field {
            comp: s("PointLight"),
            field: intensity,
        },
    )
    .unwrap();
    assert_eq!(d.text(), before);
    // Every operation was one undo step: five of them reach the first text again.
    let mut steps = 0;
    while d.undo() {
        steps += 1;
    }
    assert_eq!(steps, 5);
    assert_eq!(d.text(), before);
}

#[test]
fn the_placement_goes_to_at_and_a_drag_is_one_step() {
    let mut f = fx();
    let before = f.text(&f.hall);
    let c = Target::Entity(s("pedestal_c"));
    let d = f.docs.get_mut(&f.hall).unwrap();
    // A drag of a gizmo or a slider: three ticks, one step.
    for (x, is_final) in [(1.0, false), (2.0, false), (3.0, true)] {
        set_override(
            d,
            &c,
            "Transform",
            &path(&["translation"]),
            &vec4(x, 0.0, 0.0, 0.0),
            Some(is_final),
        )
        .unwrap();
    }
    let after = d.text().to_string();
    // `pedestal_c` is written on one line: that line changes, no other.
    assert_eq!(diff_lines(&before, &after), (1, 1), "{after}");
    assert!(
        after.contains("at: (translation: (3.0, 0.0, 0.0, 0.0))"),
        "{after}"
    );
    assert!(d.undo());
    assert_eq!(d.text(), before, "the whole drag was one step");
    // An existing `at` gets a field: one line changes.
    let a = Target::Entity(s("pedestal_a"));
    let b4 = d.text().to_string();
    set_override(
        d,
        &a,
        "Transform",
        &path(&["rotation"]),
        &Value::Tuple(
            Some(s("Euler")),
            vec![Value::Float(0.0), Value::Float(1.5), Value::Float(0.0)],
        ),
        None,
    )
    .unwrap();
    assert_eq!(diff_lines(&b4, d.text()), (1, 1));
    // Reverting a placement field takes that field out of `at`.
    revert(
        d,
        &a,
        &Revert::Field {
            comp: s("Transform"),
            field: path(&["rotation"]),
        },
    )
    .unwrap();
    assert_eq!(d.text(), b4);
}

#[test]
fn a_value_inside_a_whole_component_override_stays_in_that_line() {
    let mut f = fx();
    let c = Target::Inside {
        host: Some(s("pedestal_c")),
        path: path(&["crystal"]),
    };
    let d = f.docs.get_mut(&f.hall).unwrap();
    // A whole component (it is also how a component is added to an entity of a prefab).
    set_override(
        d,
        &c,
        "Glint",
        &[],
        &Value::Struct(None, vec![(s("size"), Value::Float(1.0))]),
        None,
    )
    .unwrap();
    let before = d.text().to_string();
    set_override(d, &c, "Glint", &path(&["size"]), &Value::Float(2.0), None).unwrap();
    let after = d.text().to_string();
    assert_eq!(diff_lines(&before, &after), (1, 1), "{after}");
    assert_eq!(after.matches("crystal:Glint").count(), 1);
    // A component revert takes the whole line.
    assert_eq!(revert(d, &c, &Revert::Component(s("Glint"))).unwrap(), 1);
}

#[test]
fn an_exposed_parameter_is_one_line_and_reaches_every_bound_field() {
    let mut f = fx();
    let c = Target::Entity(s("pedestal_c"));
    let blue = vec4(0.2, 0.4, 1.0, 1.0);
    let d = f.docs.get_mut(&f.hall).unwrap();
    let before = d.text().to_string();
    set_param(d, &c, "tint", &blue, None).unwrap();
    assert_eq!(
        diff_lines(&before, d.text()),
        (1, 1),
        "one-line entity: that line"
    );
    let r = f.resolved();
    assert_eq!(
        field_of(&r, "pedestal_c.crystal", "CrystalLook", "tint"),
        blue
    );
    assert_eq!(field_of(&r, "pedestal_c.glow", "PointLight", "color"), blue);
}

#[test]
fn apply_to_prefab_is_one_group_across_two_files_and_undoes_from_either() {
    let mut f = fx();
    let a = Target::Inside {
        host: Some(s("pedestal_a")),
        path: path(&["glow"]),
    };
    let d = f.docs.get_mut(&f.hall).unwrap();
    set_override(
        d,
        &a,
        "PointLight",
        &path(&["intensity"]),
        &Value::Float(9000.0),
        None,
    )
    .unwrap();
    let hall_before = f.text(&f.hall);
    let prefab_rel = f.rel(PREFAB_ASSET);
    let (abs, mem) = (f.abs_fn(), f.mem());
    let applied = apply_to(
        &mut f.docs,
        &f.hall,
        &a,
        &Scope::Field {
            comp: s("PointLight"),
            field: path(&["intensity"]),
        },
        PREFAB_ASSET,
        &abs,
        &mem,
    )
    .unwrap();
    assert_eq!(applied.moved, 1);
    assert_eq!(applied.files, vec![f.hall.clone(), prefab_rel.clone()]);
    // The hall lost the override (its line and the braces of the `overrides` block it was alone
    // in); the prefab changed one value, on its own line.
    let hall_after = f.text(&f.hall);
    assert_eq!(
        diff_lines(&hall_before, &hall_after),
        (3, 0),
        "{hall_after}"
    );
    let prefab_after = f.text(&prefab_rel);
    assert_eq!(diff_lines(PREFAB, &prefab_after), (1, 1), "{prefab_after}");
    assert!(prefab_after.contains("intensity: 9000.0"));
    // What the user sees: `a` still shows 9000 (it was moved, not lost), and so do the instances
    // that never overrode it (the prefab changed).
    let r = f.resolved();
    for id in ["pedestal_a", "pedestal_b", "pedestal_c"] {
        assert_eq!(
            field_of(&r, &format!("{id}.glow"), "PointLight", "intensity"),
            Value::Float(9000.0),
            "{id}"
        );
    }
    // Undo in the PREFAB's document undoes the group in both files; redo from the hall redoes both.
    f.docs.activate(&prefab_rel);
    assert!(f.docs.undo_active());
    assert_eq!(f.text(&f.hall), hall_before);
    assert_eq!(f.text(&prefab_rel), PREFAB);
    let hall = f.hall.clone();
    f.docs.activate(&hall);
    assert!(f.docs.redo_active());
    assert_eq!(f.text(&f.hall), hall_after);
    assert_eq!(f.text(&prefab_rel), prefab_after);
    // Saving both gives the clean diff on disk: the same lines.
    for (rel, r) in f.docs.save_all() {
        r.unwrap_or_else(|e| panic!("{rel}: {e}"));
    }
    let on_disk = fs::read_to_string(f.root.join(&prefab_rel)).unwrap();
    assert_eq!(diff_lines(PREFAB, &on_disk), (1, 1));
    let hall_disk = fs::read_to_string(f.root.join(&f.hall)).unwrap();
    assert_eq!(
        diff_lines(HALL, &hall_disk),
        (0, 0),
        "the hall is as it was"
    );
}

#[test]
fn an_undo_that_would_break_the_group_is_refused_not_half_done() {
    let mut f = fx();
    let a = Target::Entity(s("pedestal_a"));
    let d = f.docs.get_mut(&f.hall).unwrap();
    set_override(d, &a, "Name", &[], &Value::str("A"), None).unwrap();
    let (abs, mem) = (f.abs_fn(), f.mem());
    apply_to(&mut f.docs, &f.hall, &a, &Scope::All, RED_ASSET, &abs, &mem).unwrap();
    let red_rel = f.rel(RED_ASSET);
    // The variant now holds the override as a line of its patch.
    assert!(
        f.text(&red_rel).contains("\"root:Name\": \"A\""),
        "{}",
        f.text(&red_rel)
    );
    // The user edits the variant afterwards: its history has a later step.
    let d = f.docs.get_mut(&red_rel).unwrap();
    d.set_entry(&"".parse().unwrap(), "name", "\"Renamed\"")
        .unwrap();
    let hall = f.hall.clone();
    f.docs.activate(&hall);
    let hall_now = f.text(&f.hall);
    assert!(!f.docs.undo_active(), "refused");
    assert_eq!(f.docs.undo_blocked(), Some(red_rel.as_str()));
    assert_eq!(f.text(&f.hall), hall_now, "nothing was half undone");
    // Undo the later edit first, then the group goes.
    f.docs.activate(&red_rel);
    assert!(f.docs.undo_active());
    assert!(f.docs.undo_active());
    assert!(!f.text(&red_rel).contains("root:Name"));
    // The group is undone in both files: the instance has its override line again.
    assert!(f.text(&f.hall).contains("\"root:Name\": \"A\""));
}

#[test]
fn apply_into_a_variant_writes_its_patch_and_a_parameter_goes_to_the_prefabs_binds() {
    let mut f = fx();
    let c = Target::Entity(s("pedestal_a"));
    let green = vec4(0.1, 1.0, 0.2, 1.0);
    let d = f.docs.get_mut(&f.hall).unwrap();
    set_param(d, &c, "tint", &green, None).unwrap();
    let (abs, mem) = (f.abs_fn(), f.mem());
    // Into the variant: its own `$tint` line changes (one line), the hall's goes.
    apply_to(
        &mut f.docs,
        &f.hall,
        &c,
        &Scope::Param(s("tint")),
        RED_ASSET,
        &abs,
        &mem,
    )
    .unwrap();
    let red_after = f.text(&f.rel(RED_ASSET));
    assert_eq!(diff_lines(RED, &red_after), (1, 1), "{red_after}");
    assert!(red_after.contains("(0.1, 1.0, 0.2, 1.0)"));
    // Into the prefab: the parameter is written on each field it is bound to.
    let d = f.docs.get_mut(&f.hall).unwrap();
    set_param(d, &c, "tint", &vec4(0.5, 0.5, 0.5, 0.5), None).unwrap();
    apply_to(
        &mut f.docs,
        &f.hall,
        &c,
        &Scope::Param(s("tint")),
        PREFAB_ASSET,
        &abs,
        &mem,
    )
    .unwrap();
    let prefab = f.text(&f.rel(PREFAB_ASSET));
    assert!(prefab.contains("tint: (0.5, 0.5, 0.5, 0.5)"), "{prefab}");
    assert!(prefab.contains("color: (0.5, 0.5, 0.5, 0.5)"), "{prefab}");
    // A link that is not in the chain is refused, and nothing changes.
    let before = f.text(&f.hall);
    let err = apply_to(
        &mut f.docs,
        &f.hall,
        &c,
        &Scope::All,
        HALL_ASSET,
        &abs,
        &mem,
    );
    assert!(matches!(err, Err(SceneOpError::Refused(_))));
    assert_eq!(f.text(&f.hall), before);
}

#[test]
fn a_failed_apply_changes_nothing_in_either_file() {
    let mut f = fx();
    let a = Target::Inside {
        host: Some(s("pedestal_a")),
        path: path(&["gone"]),
    };
    let d = f.docs.get_mut(&f.hall).unwrap();
    set_override(
        d,
        &a,
        "PointLight",
        &path(&["range"]),
        &Value::Float(1.0),
        None,
    )
    .unwrap();
    let (abs, mem) = (f.abs_fn(), f.mem());
    f.docs
        .open(f.root.join("assets").join(PREFAB_ASSET))
        .unwrap();
    let (hall, prefab) = (f.text(&f.hall), f.text(&f.rel(PREFAB_ASSET)));
    // `gone` is not an entity of the prefab, and it is not a nested instance: refused up front.
    let r = apply_to(
        &mut f.docs,
        &f.hall,
        &a,
        &Scope::All,
        PREFAB_ASSET,
        &abs,
        &mem,
    );
    assert!(r.is_err(), "{r:?}");
    assert_eq!(f.text(&f.hall), hall);
    assert_eq!(f.text(&f.rel(PREFAB_ASSET)), prefab);
    assert!(
        !f.docs.get(&f.rel(PREFAB_ASSET)).unwrap().can_undo(),
        "no step left"
    );
}

#[test]
fn sealed_fields_orphans_and_tombstones() {
    let mut f = fx();
    let a = Target::Entity(s("pedestal_a"));
    let d = f.docs.get_mut(&f.hall).unwrap();
    // The prefab sealed the mesh: the file takes the line (it is text), the resolver refuses it
    // and says who sealed it.
    set_override(
        d,
        &a,
        "Mesh3d",
        &[],
        &Value::str("models/other.glb#Mesh0"),
        None,
    )
    .unwrap();
    // An override of an entity that is not in the prefab is an orphan.
    let ghost = Target::Inside {
        host: Some(s("pedestal_a")),
        path: path(&["ghost"]),
    };
    set_override(d, &ghost, "Light", &path(&["x"]), &Value::Int(1), None).unwrap();
    let r = f.resolved();
    assert!(
        r.problems
            .iter()
            .any(|p| matches!(&p.kind, ProblemKind::Sealed { by, .. } if by == PREFAB_ASSET))
    );
    let orphans: Vec<Address> = r
        .problems
        .iter()
        .filter_map(|p| match &p.kind {
            ProblemKind::Orphan { address, .. } => Some(address.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(orphans, vec![Address::parse("ghost:Light.x").unwrap()]);
    // The orphan stays in the file until it is cleaned up, and the clean-up is one step.
    assert!(f.text(&f.hall).contains("ghost:Light.x"));
    let d = f.docs.get_mut(&f.hall).unwrap();
    assert_eq!(clean(d, &a, &orphans).unwrap(), 1);
    assert!(!d.text().contains("ghost"));
    // A tombstone is one line in `removed`.
    let sparkles = Target::Inside {
        host: Some(s("pedestal_b")),
        path: path(&["sparkles"]),
    };
    let before = d.text().to_string();
    remove_inside(d, &sparkles, None).unwrap();
    assert_eq!(diff_lines(&before, d.text()), (0, 1));
    let r = f.resolved();
    assert!(r.scene.get("pedestal_b.sparkles").is_none());
    assert!(r.scene.get("pedestal_a.sparkles").is_some());
    // The root of an instance cannot be removed from inside.
    let d = f.docs.get_mut(&f.hall).unwrap();
    let root = Target::Inside {
        host: Some(s("pedestal_b")),
        path: path(&["root"]),
    };
    assert!(remove_inside(d, &root, None).is_err());
    // An entity added to the instance is one entry in `added`, under a parent of the prefab.
    let taken: HashSet<String> = ["crystal", "glow", "sparkles", "base"]
        .iter()
        .map(|x| x.to_string())
        .collect();
    let id = add_inside(
        d,
        Some("pedestal_b"),
        &path(&["crystal"]),
        "Glow",
        vec![],
        &taken,
    )
    .unwrap();
    assert_eq!(id, "glow_2");
    let r = f.resolved();
    assert_eq!(
        r.scene.get("pedestal_b.glow_2").unwrap().parent.as_deref(),
        Some("pedestal_b.crystal")
    );
}

#[test]
fn instantiating_refuses_a_loop_and_writes_one_entity() {
    let mut f = fx();
    let mem = f.mem();
    let d = f.docs.get_mut(&f.hall).unwrap();
    let before = d.text().to_string();
    let id = instantiate(
        d,
        HALL_ASSET,
        PREFAB_ASSET,
        "Pedestal D",
        None,
        Some([1.0, 0.0, 2.0]),
        &mem,
    )
    .unwrap();
    assert_eq!(id, "pedestal_d");
    let after = d.text().to_string();
    let back = format::read(&after).unwrap();
    let e = back.get("pedestal_d").unwrap();
    assert_eq!(e.instance.as_ref().unwrap().of, PREFAB_ASSET);
    assert_eq!(e.instance.as_ref().unwrap().patch.len(), 1);
    // A scene that contains the hall cannot be put in the hall.
    let mut mem2 = MemLoader::new();
    mem2.add(
        "a.scene.ron",
        r#"( entities: [ ( id: "h", name: "H", of: "scenes/levels/hall.scene.ron" ) ] )"#,
    )
    .add(HALL_ASSET, &after);
    let err = instantiate(d, HALL_ASSET, "a.scene.ron", "A", None, None, &mem2);
    assert!(
        matches!(&err, Err(SceneOpError::Refused(m)) if m.contains("loop")),
        "{err:?}"
    );
    // One undo takes the instance back.
    assert!(d.undo());
    assert_eq!(d.text(), before);
}

#[test]
fn a_variant_opened_by_itself_takes_overrides_in_its_own_patch() {
    let mut f = fx();
    let red = f.docs.open(f.root.join("assets").join(RED_ASSET)).unwrap();
    let before = f.text(&red);
    let inside = Target::Inside {
        host: None,
        path: path(&["glow"]),
    };
    let d = f.docs.get_mut(&red).unwrap();
    set_override(
        d,
        &inside,
        "PointLight",
        &path(&["range"]),
        &Value::Float(3.0),
        None,
    )
    .unwrap();
    let after = d.text().to_string();
    assert_eq!(diff_lines(&before, &after), (0, 1), "{after}");
    // The comment survived and the variant resolves with the change as its own (the top).
    assert!(after.starts_with("// a variant is only a base and a patch"));
    let abs = f.abs_fn();
    let loader = f.cache.loader(&f.docs, &abs);
    let scene = scene::read(f.docs.get(&red).unwrap()).unwrap();
    let ins = inspect(&scene, "glow", &loader).unwrap();
    assert_eq!(
        source_of(ins.layers_of("PointLight"), &path(&["range"])),
        Source::Overridden
    );
    assert_eq!(
        source_of(ins.layers_of("PointLight"), &path(&["intensity"])),
        Source::Inherited(PREFAB_ASSET.into())
    );
}

#[test]
fn editing_a_prefab_updates_every_instance_and_the_cache_notices() {
    let mut f = fx();
    let abs = f.abs_fn();
    let stamps = {
        let loader = f.cache.loader(&f.docs, &abs);
        let hall = scene::read(f.docs.get(&f.hall).unwrap()).unwrap();
        let r = resolve(&hall, &loader);
        let st = loader.stamps(&r.deps);
        assert!(loader.fresh(&st));
        st
    };
    // The prefab is open and edited (unsaved): the instances follow the text, not the disk.
    let prefab_rel = f
        .docs
        .open(f.root.join("assets").join(PREFAB_ASSET))
        .unwrap();
    let d = f.docs.get_mut(&prefab_rel).unwrap();
    scene::set_field(
        d,
        "glow",
        "PointLight",
        &path(&["intensity"]),
        &Value::Float(1.0),
        None,
    )
    .unwrap();
    {
        let loader = f.cache.loader(&f.docs, &abs);
        assert!(!loader.fresh(&stamps), "the prefab's revision moved");
    }
    let r = f.resolved();
    for id in ["pedestal_a", "pedestal_b", "pedestal_c"] {
        assert_eq!(
            field_of(&r, &format!("{id}.glow"), "PointLight", "intensity"),
            Value::Float(1.0)
        );
    }
    // The disk still has the old one.
    assert!(
        fs::read_to_string(f.root.join("assets").join(PREFAB_ASSET))
            .unwrap()
            .contains("4000.0")
    );
}
