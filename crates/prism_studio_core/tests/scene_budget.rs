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
