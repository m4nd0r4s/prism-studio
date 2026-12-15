//! What a big scene costs (session S4): 2,000 entities in a tree, two components each.
//!
//! ```sh
//! cargo test -p prism_studio_core --test scene_budget --release -- --nocapture
//! ```
//!
//! The document is the truth, so every edit is a text splice **and** a read of the whole scene
//! again (the SDM is derived, never patched). The test measures that read, the rows of the tree,
//! and an edit end to end (the operation, which reads the scene to check it, then the splice).

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Instant;

use prism_scene::{Value, format};
use prism_studio_core::document::Documents;
use prism_studio_core::kind::KindRegistry;
use prism_studio_core::scene;

const N: usize = 2000;

fn big_scene() -> String {
    let mut s =
        String::from("(\n    version: 1,\n    role: Level,\n    name: \"Big\",\n    entities: [\n");
    for i in 0..N {
        // A tree: each entity's parent is an earlier one, about 4 children each.
        let parent = if i == 0 {
            String::new()
        } else {
            format!(", parent: \"e{}\"", (i - 1) / 4)
        };
        let _ = writeln!(
            s,
            "        ( id: \"e{i}\", name: \"Entity {i}\"{parent}, components: {{ \"Transform\": ( translation: ({i}.0, 0.0, 0.0) ), \"PointLight\": ( intensity: {}.0 ) }} ),",
            800 + i
        );
    }
    s.push_str("    ],\n)\n");
    s
}

#[test]
fn a_scene_of_two_thousand_entities() {
    let text = big_scene();
    let t = Instant::now();
    let scene = format::read(&text).unwrap();
    let read = t.elapsed();
    assert_eq!(scene.entities.len(), N);

    let t = Instant::now();
    let rows = scene.rows(&|_| false);
    let rows_time = t.elapsed();
    assert_eq!(rows.len(), N);
    let t = Instant::now();
    let found = scene.search("entity 19");
    let search = t.elapsed();
    assert!(!found.is_empty());

    // An edit through a real document, end to end.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets/scenes")).unwrap();
    std::fs::write(dir.path().join("assets/scenes/big.scene.ron"), &text).unwrap();
    let mut docs = Documents::new(dir.path(), Arc::new(KindRegistry::builtin()));
    let rel = docs.open("assets/scenes/big.scene.ron").unwrap();
    let doc = docs.get_mut(&rel).unwrap();
    let t = Instant::now();
    scene::set_field(
        doc,
        "e1500",
        "PointLight",
        &["intensity".into()],
        &Value::Float(9.0),
        Some(false),
    )
    .unwrap();
    let edit = t.elapsed();
    let t = Instant::now();
    scene::rename(doc, "e1500", "Renamed").unwrap();
    let rename = t.elapsed();
    let t = Instant::now();
    scene::reparent(doc, "e1999", Some("e3"), scene::Place::Keep).unwrap();
    let reparent = t.elapsed();
    let t = Instant::now();
    scene::delete(doc, &["e1".to_string()]).unwrap();
    let delete = t.elapsed();
    let deleted = N - scene::read(doc).unwrap().entities.len();
    let t = Instant::now();
    assert!(doc.undo());
    let undo = t.elapsed();

    println!(
        "SCENE_BUDGET {N} entities, {} KiB: read {:.1} ms, rows {:.2} ms, search {:.2} ms, \
         set_field {:.1} ms, rename {:.1} ms, reparent {:.1} ms, delete of a subtree ({deleted} entities) \
         {:.1} ms, undo of it {:.1} ms",
        text.len() / 1024,
        read.as_secs_f64() * 1e3,
        rows_time.as_secs_f64() * 1e3,
        search.as_secs_f64() * 1e3,
        edit.as_secs_f64() * 1e3,
        rename.as_secs_f64() * 1e3,
        reparent.as_secs_f64() * 1e3,
        delete.as_secs_f64() * 1e3,
        undo.as_secs_f64() * 1e3,
    );
    // Loose, so a debug build and a loaded machine pass; the release numbers are in the docs.
    assert!(
        read.as_millis() < 2000,
        "reading {N} entities took {read:?}"
    );
    assert!(edit.as_millis() < 3000, "one edit took {edit:?}");
}

/// A hall of many instances of a few prefabs (session S8): what resolving costs, cold (the prefabs
/// are parsed) and warm (they are cached), an override written, and an Apply to prefab with
/// thousands of instances reading it.
#[test]
fn a_hall_of_many_instances() {
    use prism_scene::resolve::resolve;
    use prism_studio_core::instance::{
        SceneCache, Scope, Target, apply_to, set_override, target_of,
    };

    const INSTANCES: usize = 2000;
    let prefab = "(\n    version: 1, role: Prefab, name: \"Pillar\",\n    entities: [\n        ( id: \"base\", name: \"Base\", components: { \"Transform\": ( translation: (0.0, 0.0, 0.0) ) } ),\n        ( id: \"shaft\", name: \"Shaft\", parent: \"base\", components: { \"Transform\": ( translation: (0.0, 1.0, 0.0) ) } ),\n        ( id: \"cap\", name: \"Cap\", parent: \"shaft\", components: { \"Transform\": ( translation: (0.0, 2.0, 0.0) ) } ),\n        ( id: \"lamp\", name: \"Lamp\", parent: \"cap\", components: { \"PointLight\": ( intensity: 4000.0, range: 6.0 ) } ),\n    ],\n)\n";
    let variant = "( version: 1, role: Variant, name: \"Pillar (tall)\", base: \"prefabs/pillar.prefab.ron\", overrides: { \"shaft:Transform.translation\": (0.0, 3.0, 0.0) } )\n";
    let mut hall = String::from(
        "(\n    version: 1,\n    role: Level,\n    name: \"Big hall\",\n    entities: [\n",
    );
    for i in 0..INSTANCES {
        let of = if i % 2 == 0 {
            "prefabs/pillar.prefab.ron"
        } else {
            "prefabs/pillar_tall.prefab.ron"
        };
        let _ = writeln!(
            hall,
            "        ( id: \"p{i}\", name: \"Pillar {i}\", of: \"{of}\",\n          at: ( translation: ({i}.0, 0.0, 0.0) ),\n          overrides: {{\n              \"lamp:PointLight.intensity\": {}.0,\n          }} ),",
            1000 + i
        );
    }
    hall.push_str("    ],\n)\n");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (rel, text) in [
        ("assets/prefabs/pillar.prefab.ron", prefab),
        ("assets/prefabs/pillar_tall.prefab.ron", variant),
        ("assets/hall.scene.ron", hall.as_str()),
    ] {
        std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
        std::fs::write(root.join(rel), text).unwrap();
    }
    let mut docs = Documents::new(root, Arc::new(KindRegistry::builtin()));
    let rel = docs.open(root.join("assets/hall.scene.ron")).unwrap();
    let abs = {
        let root = root.to_path_buf();
        move |a: &str| Some(root.join("assets").join(a))
    };
    let cache = SceneCache::default();
    let t = Instant::now();
    let raw = scene::read(docs.get(&rel).unwrap()).unwrap();
    let read = t.elapsed();
    let loader = cache.loader(&docs, &abs);
    let t = Instant::now();
    let cold = resolve(&raw, &loader);
    let cold_t = t.elapsed();
    let t = Instant::now();
    let warm = resolve(&raw, &loader);
    let warm_t = t.elapsed();
    assert_eq!(warm.scene.entities.len(), INSTANCES * 4);
    assert!(cold.problems.is_empty());
    let t = Instant::now();
    let rows = warm.scene.rows(&|_| false);
    let rows_t = t.elapsed();
    assert_eq!(rows.len(), INSTANCES * 4);
    // An override of one instance, end to end: the read of the scene to find the site, the splice.
    let target = target_of(&raw, "p1500.lamp");
    assert!(matches!(target, Target::Inside { .. }));
    let doc = docs.get_mut(&rel).unwrap();
    let t = Instant::now();
    set_override(
        doc,
        &target,
        "PointLight",
        &["range".to_string()],
        &Value::Float(2.0),
        None,
    )
    .unwrap();
    let edit = t.elapsed();
    // Apply to prefab with 2,000 instances open: one override, two files.
    let mut mem = prism_scene::resolve::MemLoader::new();
    for a in [
        "prefabs/pillar.prefab.ron",
        "prefabs/pillar_tall.prefab.ron",
    ] {
        mem.add(
            a,
            &std::fs::read_to_string(root.join("assets").join(a)).unwrap(),
        );
    }
    let t = Instant::now();
    apply_to(
        &mut docs,
        &rel,
        &target,
        &Scope::All,
        "prefabs/pillar.prefab.ron",
        &abs,
        &mem,
    )
    .unwrap();
    let apply = t.elapsed();
    let t = Instant::now();
    assert!(docs.undo_active() || docs.activate(&rel) && docs.undo_active());
    let undo = t.elapsed();
    println!(
        "INSTANCE_BUDGET {INSTANCES} instances of a 4-entity prefab ({} entities, {} KiB): read {:.1} ms, \
         resolve cold {:.1} ms, warm {:.1} ms, rows {:.1} ms, one override {:.1} ms, Apply to prefab {:.1} ms, \
         undo of the group {:.1} ms",
        INSTANCES * 4,
        hall.len() / 1024,
        read.as_secs_f64() * 1e3,
        cold_t.as_secs_f64() * 1e3,
        warm_t.as_secs_f64() * 1e3,
        rows_t.as_secs_f64() * 1e3,
        edit.as_secs_f64() * 1e3,
        apply.as_secs_f64() * 1e3,
        undo.as_secs_f64() * 1e3,
    );
    assert!(cold_t.as_millis() < 5000, "resolving took {cold_t:?}");
}
